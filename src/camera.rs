//! Camera (and optional mic) with AVFoundation: a live preview, and recording to a .mov.
//! ffmpeg's avfoundation input gets no frames from some cameras (e.g. DJI Osmo Pocket 3).
//! Open and drop a session on the main thread: stopRunning waits on it.

use crate::live::FrameSlot;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_av_foundation::*;
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString, NSURL};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest side of preview frames.
const PREVIEW_MAX: usize = 640;
const PREVIEW_EVERY: Duration = Duration::from_millis(66);

pub struct RecIvars {
    done: Arc<AtomicBool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RustyCutterCameraDelegate"]
    #[ivars = RecIvars]
    struct RecDelegate;

    unsafe impl NSObjectProtocol for RecDelegate {}

    unsafe impl AVCaptureFileOutputRecordingDelegate for RecDelegate {
        #[unsafe(method(captureOutput:didFinishRecordingToOutputFileAtURL:fromConnections:error:))]
        fn did_finish(
            &self,
            _o: &AVCaptureFileOutput,
            _u: &NSURL,
            _c: &NSArray<AVCaptureConnection>,
            _e: Option<&NSError>,
        ) {
            self.ivars().done.store(true, Ordering::SeqCst);
        }
    }
);

pub struct PreviewIvars {
    frames: FrameSlot,
    last: Mutex<Option<Instant>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RustyCutterCameraPreview"]
    #[ivars = PreviewIvars]
    struct PreviewDelegate;

    unsafe impl NSObjectProtocol for PreviewDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for PreviewDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(&self, _o: &AVCaptureOutput, sb: &CMSampleBuffer, _c: &AVCaptureConnection) {
            let iv = self.ivars();
            {
                let mut last = iv.last.lock().unwrap();
                if last.map(|t| t.elapsed() < PREVIEW_EVERY).unwrap_or(false) {
                    return;
                }
                *last = Some(Instant::now());
            }
            if let Some((w, h, rgba)) = unsafe { copy_frame(sb) } {
                iv.frames.put(w, h, rgba);
            }
        }
    }
);

/// BGRA sample buffer to a small RGBA frame (nearest neighbour downscale).
unsafe fn copy_frame(sb: &CMSampleBuffer) -> Option<(usize, usize, Vec<u8>)> {
    let pb = sb.image_buffer()?;
    if CVPixelBufferLockBaseAddress(&pb, CVPixelBufferLockFlags::ReadOnly) != 0 {
        return None;
    }
    let (sw, sh) = (CVPixelBufferGetWidth(&pb), CVPixelBufferGetHeight(&pb));
    let stride = CVPixelBufferGetBytesPerRow(&pb);
    let base = CVPixelBufferGetBaseAddress(&pb) as *const u8;
    let mut out = None;
    if !base.is_null() && sw > 0 && sh > 0 && stride >= sw * 4 {
        let src = std::slice::from_raw_parts(base, stride * sh);
        let step = sw.max(sh).div_ceil(PREVIEW_MAX).max(1);
        let (w, h) = (sw / step, sh / step);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let row = &src[y * step * stride..];
            for x in 0..w {
                let p = &row[x * step * 4..x * step * 4 + 4];
                rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        out = Some((w, h, rgba));
    }
    CVPixelBufferUnlockBaseAddress(&pb, CVPixelBufferLockFlags::ReadOnly);
    out
}

/// (name, unique id) of every camera.
pub fn list_cameras() -> Vec<(String, String)> {
    unsafe {
        let types = NSArray::from_slice(&[
            AVCaptureDeviceTypeExternal,
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            AVCaptureDeviceTypeContinuityCamera,
        ]);
        let ds = AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &types,
            AVMediaTypeVideo,
            AVCaptureDevicePosition::Unspecified,
        );
        ds.devices()
            .iter()
            .map(|d| (d.localizedName().to_string(), d.uniqueID().to_string()))
            .collect()
    }
}

/// Some cameras (DJI Osmo) default to a tall format and letterbox a level camera into it.
/// Pick the largest landscape format up to 1920x1080 instead.
unsafe fn prefer_landscape(dev: &AVCaptureDevice) {
    let mut best: Option<(i64, Retained<AVCaptureDeviceFormat>)> = None;
    for f in dev.formats().iter() {
        let d = objc2_core_media::CMVideoFormatDescriptionGetDimensions(&f.formatDescription());
        let (w, h) = (d.width as i64, d.height as i64);
        if w >= h && w <= 1920 && best.as_ref().map(|b| w * h > b.0).unwrap_or(true) {
            best = Some((w * h, f));
        }
    }
    if let Some((_, f)) = best {
        if dev.lockForConfiguration().is_ok() {
            dev.setActiveFormat(&f);
            dev.unlockForConfiguration();
        }
    }
}

fn err_text(e: &NSError) -> String {
    e.localizedDescription().to_string()
}

/// A running camera (plus mic): live preview frames, and recording on demand.
pub struct CameraSession {
    session: Retained<AVCaptureSession>,
    movie: Retained<AVCaptureMovieFileOutput>,
    rec_delegate: Retained<RecDelegate>,
    _preview: Retained<PreviewDelegate>,
    _queue: dispatch2::DispatchRetained<DispatchQueue>,
    pub frames: FrameSlot,
    pub camera_id: String,
    pub mic_id: Option<String>,
    pub stopped_at: Option<Instant>,
}

impl CameraSession {
    pub fn open(camera_id: &str, mic_id: Option<&str>) -> Result<Self, String> {
        unsafe {
            let dev = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(camera_id))
                .ok_or("Camera not found. Is it still connected?")?;
            let session = AVCaptureSession::new();
            session.beginConfiguration();
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&dev).map_err(|e| {
                format!(
                    "Cannot open the camera: {}. If access is blocked, allow it in System Settings > Privacy & Security > Camera.",
                    err_text(&e)
                )
            })?;
            if !session.canAddInput(&input) {
                return Err("The camera is busy in another app.".into());
            }
            session.addInput(&input);
            if let Some(mic) = mic_id {
                let md = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(mic))
                    .ok_or("Microphone not found.")?;
                let mi = AVCaptureDeviceInput::deviceInputWithDevice_error(&md)
                    .map_err(|e| format!("Cannot open the microphone: {}", err_text(&e)))?;
                if !session.canAddInput(&mi) {
                    return Err("The microphone is busy in another app.".into());
                }
                session.addInput(&mi);
            }

            let movie = AVCaptureMovieFileOutput::new();
            if !session.canAddOutput(&movie) {
                return Err("Cannot record from this camera.".into());
            }
            session.addOutput(&movie);

            // Live preview frames, BGRA.
            let frames = FrameSlot::default();
            let data = AVCaptureVideoDataOutput::new();
            let key = NSString::from_str("PixelFormatType");
            let val = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
            let settings = NSDictionary::<NSString, AnyObject>::from_slices(&[&*key], &[val.as_ref()]);
            data.setVideoSettings(Some(&settings));
            data.setAlwaysDiscardsLateVideoFrames(true);
            let preview = PreviewDelegate::alloc().set_ivars(PreviewIvars { frames: frames.clone(), last: Mutex::new(None) });
            let preview: Retained<PreviewDelegate> = msg_send![super(preview), init];
            let queue = DispatchQueue::new("rustycutter.camera", None);
            data.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*preview)), Some(&queue));
            if session.canAddOutput(&data) {
                session.addOutput(&data);
            }
            session.commitConfiguration();
            // After commit, or the session preset puts its own format back.
            // Setting a format switches the session to input priority by itself.
            prefer_landscape(&dev);
            session.startRunning();

            let rec_delegate = RecDelegate::alloc().set_ivars(RecIvars { done: Arc::new(AtomicBool::new(false)) });
            let rec_delegate: Retained<RecDelegate> = msg_send![super(rec_delegate), init];
            Ok(Self {
                session,
                movie,
                rec_delegate,
                _preview: preview,
                _queue: queue,
                frames,
                camera_id: camera_id.to_string(),
                mic_id: mic_id.map(|s| s.to_string()),
                stopped_at: None,
            })
        }
    }

    /// Starts writing `file` and returns once the first media has been written (at most 10 s).
    pub fn start_recording(&mut self, file: &Path) -> Result<(), String> {
        unsafe {
            self.rec_delegate.ivars().done.store(false, Ordering::SeqCst);
            self.stopped_at = None;
            let _ = std::fs::remove_file(file);
            let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
            self.movie
                .startRecordingToOutputFileURL_recordingDelegate(&url, ProtocolObject::from_ref(&*self.rec_delegate));
            let t = Instant::now();
            while self.movie.recordedDuration().value == 0 {
                if t.elapsed() > Duration::from_secs(10) {
                    self.movie.stopRecording();
                    return Err("The camera sends no picture. Close other apps using it and try again.".into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        }
    }

    pub fn stop_recording(&mut self) {
        unsafe { self.movie.stopRecording() };
        self.stopped_at = Some(Instant::now());
    }

    /// True once writing has ended.
    pub fn finished(&self) -> bool {
        self.rec_delegate.ivars().done.load(Ordering::SeqCst) || unsafe { !self.movie.isRecording() }
    }
}

impl Drop for CameraSession {
    fn drop(&mut self) {
        unsafe {
            if self.movie.isRecording() {
                self.movie.stopRecording();
            }
            self.session.stopRunning();
        }
    }
}

#[repr(C)]
struct PropAddr {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreMediaIO", kind = "framework")]
extern "C" {
    fn CMIOObjectSetPropertyData(obj: u32, addr: *const PropAddr, qsize: u32, q: *const std::ffi::c_void, size: u32, data: *const std::ffi::c_void) -> i32;
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectSetPropertyData(obj: u32, addr: *const PropAddr, qsize: u32, q: *const std::ffi::c_void, size: u32, data: *const std::ffi::c_void) -> i32;
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// Lets a running app see cameras and mics plugged in later. By default CoreMediaIO
/// and CoreAudio deliver device changes on a run loop this app never gets them on;
/// with no run loop set they use their own thread. Call once at startup.
pub fn watch_devices() {
    let addr = PropAddr { selector: fourcc(b"rnlp"), scope: fourcc(b"glob"), element: 0 };
    let none: *const std::ffi::c_void = std::ptr::null();
    let size = std::mem::size_of::<*const std::ffi::c_void>() as u32;
    let data = &none as *const _ as *const std::ffi::c_void;
    unsafe {
        // 1 is the system object for both.
        CMIOObjectSetPropertyData(1, &addr, 0, std::ptr::null(), size, data);
        AudioObjectSetPropertyData(1, &addr, 0, std::ptr::null(), size, data);
    }
}
