//! Recording: screen or one window via ScreenCaptureKit (with mic and system audio),
//! camera via AVFoundation. Files land in the project folder and are added to its timeline.

use crate::camera::CameraSession;
use screencapturekit::audio_devices::AudioInputDevice;
use screencapturekit::prelude::*;
use screencapturekit::recording_output::{
    SCRecordingOutput, SCRecordingOutputCodec, SCRecordingOutputConfiguration,
    SCRecordingOutputFileType,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq)]
pub enum Source {
    Display(u32),
    Window(u32),
    CameraOnly,
}

#[derive(Clone)]
pub struct WindowInfo {
    pub id: u32,
    pub label: String,
}

#[derive(Clone)]
pub struct DisplayInfo {
    pub id: u32,
    pub label: String,
}

#[derive(Clone, Default)]
pub struct Devices {
    pub displays: Vec<DisplayInfo>,
    pub windows: Vec<WindowInfo>,
    /// (name, id)
    pub cameras: Vec<(String, String)>,
    /// (id, name)
    pub mics: Vec<(String, String)>,
    pub default_mic: Option<usize>,
}

#[derive(Clone)]
pub struct Options {
    pub source: Source,
    /// Camera (name, id), or None for no camera.
    pub camera: Option<(String, String)>,
    /// Microphone (id, name), or None.
    pub mic: Option<(String, String)>,
    pub system_audio: bool,
    pub cursor: bool,
}

pub fn list_devices() -> Result<Devices, String> {
    let content = SCShareableContent::get().map_err(|e| {
        format!("Screen recording not allowed. Enable it in System Settings > Privacy & Security > Screen Recording. ({e:?})")
    })?;
    let displays = content
        .displays()
        .iter()
        .enumerate()
        .map(|(i, d)| DisplayInfo {
            id: d.display_id(),
            label: format!("Screen {} ({}x{})", i + 1, d.width(), d.height()),
        })
        .collect();
    let me = std::process::id() as i32;
    let mut windows: Vec<WindowInfo> = content
        .windows()
        .iter()
        .filter(|w| w.window_layer() == 0 && w.is_on_screen() && w.frame().size.width > 120.0)
        .filter_map(|w| {
            let app = w.owning_application()?;
            if app.process_id() == me {
                return None;
            }
            let title = w.title().unwrap_or_default();
            let label = if title.is_empty() {
                app.application_name()
            } else {
                format!("{} - {}", app.application_name(), title)
            };
            Some(WindowInfo { id: w.window_id(), label })
        })
        .collect();
    windows.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));

    let (mics, default_mic) = AudioInputDevice::list_with_default();
    Ok(Devices {
        displays,
        windows,
        cameras: crate::camera::list_cameras(),
        mics: mics.into_iter().map(|m| (m.id, m.name)).collect(),
        default_mic,
    })
}

/// Cameras and mics only: cheap, polled so a camera plugged in later shows up.
pub fn list_av() -> (Vec<(String, String)>, Vec<(String, String)>, Option<usize>) {
    let (mics, default_mic) = AudioInputDevice::list_with_default();
    (crate::camera::list_cameras(), mics.into_iter().map(|m| (m.id, m.name)).collect(), default_mic)
}

struct Noop;
impl SCStreamOutputTrait for Noop {
    fn did_output_sample_buffer(&self, _s: CMSampleBuffer, _t: SCStreamOutputType) {}
}

pub struct Recording {
    pub started: Instant,
    stream: Option<(SCStream, SCRecordingOutput)>,
    camera: Option<CameraSession>,
    screen_file: Option<PathBuf>,
    camera_file: Option<PathBuf>,
    screen_stopped: Option<Instant>,
    stop_requested: Option<Instant>,
}

pub struct Recorded {
    pub screen: Option<PathBuf>,
    pub camera: Option<PathBuf>,
    /// Seconds between stopping the screen and stopping the camera.
    pub camera_stop_after_screen: f64,
}

/// Root folder for projects and loose recordings.
pub fn recordings_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Movies").join("Rusty Cutter")
}

/// Local time like "2026-12-25 14.03.09", safe in file names.
pub fn stamp() -> String {
    let out = Command::new("date").arg("+%Y-%m-%d %H.%M.%S").output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "recording".into())
}

impl Recording {
    /// Starts recording into `dir`. `camera` is an already open session for `opts.camera`
    /// (with `opts.mic`); without one it is opened here. Call on the main thread.
    pub fn start(opts: &Options, dir: &Path, camera: Option<CameraSession>) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let name = stamp();

        // Camera first: it records the mic too, in sync with the face.
        let mut cam = None;
        let mut camera_file = None;
        if let Some((_, cam_id)) = &opts.camera {
            let mic = opts.mic.as_ref().map(|m| m.0.as_str());
            let mut c = match camera {
                Some(c) if &c.camera_id == cam_id && c.mic_id.as_deref() == mic => c,
                _ => CameraSession::open(cam_id, mic)?,
            };
            let file = dir.join(format!("{name} camera.mov"));
            c.start_recording(&file)?;
            cam = Some(c);
            camera_file = Some(file);
        }

        let mut stream = None;
        let mut screen_file = None;
        if opts.source != Source::CameraOnly {
            let file = dir.join(format!("{name} screen.mp4"));
            match start_screen(opts, &file) {
                Ok(s) => stream = Some(s),
                Err(e) => {
                    if let Some(c) = &mut cam {
                        c.stop_recording();
                    }
                    return Err(e);
                }
            }
            screen_file = Some(file);
        }
        Ok(Self {
            started: Instant::now(),
            stream,
            camera: cam,
            screen_file,
            camera_file,
            screen_stopped: None,
            stop_requested: None,
        })
    }

    /// Live camera frames while recording.
    pub fn camera_frames(&self) -> Option<crate::live::FrameSlot> {
        self.camera.as_ref().map(|c| c.frames.clone())
    }

    /// Ask everything to stop. Poll `is_finished`, then call `finish`.
    pub fn request_stop(&mut self) {
        if self.stop_requested.is_some() {
            return;
        }
        if let Some((s, _)) = &self.stream {
            let _ = s.stop_capture();
            self.screen_stopped = Some(Instant::now());
        }
        if let Some(c) = &mut self.camera {
            c.stop_recording();
        }
        self.stop_requested = Some(Instant::now());
    }

    pub fn is_stopping(&self) -> bool {
        self.stop_requested.is_some()
    }

    pub fn is_finished(&self) -> bool {
        let Some(t) = self.stop_requested else { return false };
        let waited = t.elapsed();
        // The screen file needs a moment to be finalized.
        let screen_ok = self.stream.is_none() || waited > Duration::from_millis(800);
        let camera_ok = self.camera.as_ref().map(|c| c.finished()).unwrap_or(true);
        (screen_ok && camera_ok) || waited > Duration::from_secs(8)
    }

    /// The files, and the camera session back so its preview can go on.
    pub fn finish(mut self) -> (Recorded, Option<CameraSession>) {
        let after = match (self.screen_stopped, self.camera.as_ref().and_then(|c| c.stopped_at)) {
            (Some(s), Some(c)) => c.duration_since(s).as_secs_f64(),
            _ => 0.0,
        };
        self.stream = None;
        let rec = Recorded {
            screen: self.screen_file.take(),
            camera: self.camera_file.take(),
            camera_stop_after_screen: after,
        };
        (rec, self.camera.take())
    }
}

/// Filter for a display (without this app) or one window, and its size in pixels.
pub fn content_filter(source: &Source) -> Result<(SCContentFilter, f64, f64), String> {
    let e = |x: SCError| format!("Screen capture: {x:?}");
    let content = SCShareableContent::get().map_err(|x| {
        format!("Screen recording not allowed. Enable it in System Settings > Privacy & Security > Screen Recording. ({x:?})")
    })?;
    let displays = content.displays();
    let main = displays.first().ok_or("No display found")?;
    let scale_of = |d: &SCDisplay| {
        let px = core_graphics::display::CGDisplay::new(d.display_id()).pixels_wide() as f64;
        (px / d.width().max(1) as f64).max(1.0)
    };
    match source {
        Source::Display(id) => {
            let d = displays.iter().find(|d| d.display_id() == *id).unwrap_or(main);
            let me = std::process::id() as i32;
            let apps = content.applications();
            let mine: Vec<&SCRunningApplication> = apps.iter().filter(|a| a.process_id() == me).collect();
            let s = scale_of(d);
            let filter = SCContentFilter::create()
                .with_display(d)
                .with_excluding_windows(&[])
                .with_excluding_applications(&mine, &[])
                .build()
                .map_err(e)?;
            Ok((filter, d.width() as f64 * s, d.height() as f64 * s))
        }
        Source::Window(id) => {
            let wins = content.windows();
            let win = wins.iter().find(|w| w.window_id() == *id).ok_or("That window is gone. Refresh the list.")?;
            let f = win.frame();
            let s = scale_of(main);
            let filter = SCContentFilter::create().with_window(win).build().map_err(e)?;
            Ok((filter, f.size.width * s, f.size.height * s))
        }
        Source::CameraOnly => Err("No screen in camera only mode".into()),
    }
}

fn start_screen(opts: &Options, file: &Path) -> Result<(SCStream, SCRecordingOutput), String> {
    let e = |x: SCError| format!("Screen capture: {x:?}");
    let (filter, w, h) = content_filter(&opts.source)?;

    let mut cfg = SCStreamConfiguration::new()
        .with_width((w as u32).max(2) & !1)
        .with_height((h as u32).max(2) & !1)
        .with_fps(30)
        .with_shows_cursor(opts.cursor)
        .with_captures_audio(opts.system_audio)
        .with_excludes_current_process_audio(true);
    // The mic goes here only when there is no camera to carry it.
    if let (Some((mic_id, _)), None) = (&opts.mic, &opts.camera) {
        cfg = cfg
            .with_captures_microphone(true)
            .map_err(e)?
            .with_microphone_capture_device_id(mic_id)
            .map_err(e)?;
    }
    let rc = SCRecordingOutputConfiguration::new()
        .map_err(e)?
        .with_output_url(file)
        .map_err(|x| format!("Bad output path: {x:?}"))?
        .with_video_codec(SCRecordingOutputCodec::H264)
        .with_output_file_type(SCRecordingOutputFileType::MP4);
    let rec = SCRecordingOutput::new(&rc).ok_or("Recording needs macOS 15 or newer")?;
    let mut stream = SCStream::new(&filter, &cfg).map_err(e)?;
    stream.add_output_handler(Noop, SCStreamOutputType::Screen).map_err(e)?;
    stream.add_recording_output(&rec).map_err(e)?;
    stream.start_capture().map_err(e)?;
    Ok((stream, rec))
}
