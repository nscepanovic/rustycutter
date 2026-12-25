//! Live previews for the record screen: a small screen/window stream with its
//! sound level, and a microphone level meter. Nothing here writes files.

use crate::recorder::{content_filter, Source};
use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use screencapturekit::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Longest side of preview frames.
const PREVIEW_MAX: f64 = 1280.0;

#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub seq: u64,
}

/// Latest frame from a background producer.
#[derive(Clone, Default)]
pub struct FrameSlot(Arc<Mutex<Option<Frame>>>);

impl FrameSlot {
    pub fn put(&self, w: usize, h: usize, rgba: Vec<u8>) {
        let mut g = self.0.lock().unwrap();
        let seq = g.as_ref().map(|f| f.seq + 1).unwrap_or(1);
        *g = Some(Frame { w, h, rgba, seq });
    }
    /// The frame, if it is newer than `seen`.
    pub fn newer(&self, seen: u64) -> Option<Frame> {
        self.0.lock().unwrap().as_ref().filter(|f| f.seq > seen).cloned()
    }
}

/// Peak level 0..1, written by an audio callback.
#[derive(Clone, Default)]
pub struct Level(Arc<AtomicU32>);

impl Level {
    pub fn push(&self, samples: impl Iterator<Item = f32>) {
        let peak = samples.fold(0.0f32, |m, s| m.max(s.abs())).min(1.0);
        let old = f32::from_bits(self.0.load(Ordering::Relaxed));
        self.0.store(peak.max(old).to_bits(), Ordering::Relaxed);
    }
    /// Reads and resets the peak since the last read.
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Ordering::Relaxed))
    }
}

/// Picture area inside black bars (x, y, w, h), when the bars are worth cutting.
pub fn black_bars(f: &Frame) -> Option<(usize, usize, usize, usize)> {
    let lit = |x: usize, y: usize| {
        let i = (y * f.w + x) * 4;
        let p = &f.rgba[i..i + 3];
        p[0] as u32 + p[1] as u32 + p[2] as u32 > 60
    };
    let row_lit = |y: usize| (0..f.w).step_by(4).any(|x| lit(x, y));
    let col_lit = |x: usize, y0: usize, y1: usize| (y0..y1).step_by(4).any(|y| lit(x, y));
    let top = (0..f.h).find(|&y| row_lit(y))?;
    let bottom = (0..f.h).rev().find(|&y| row_lit(y))? + 1;
    let left = (0..f.w).find(|&x| col_lit(x, top, bottom))?;
    let right = (0..f.w).rev().find(|&x| col_lit(x, top, bottom))? + 1;
    let (w, h) = (right - left, bottom - top);
    let cut = w * 100 < f.w * 95 || h * 100 < f.h * 95;
    (cut && w >= 32 && h >= 32).then_some((left, top, w, h))
}

/// A part of a frame.
pub fn crop(f: &Frame, (x, y, w, h): (usize, usize, usize, usize)) -> Frame {
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let i = (row * f.w + x) * 4;
        rgba.extend_from_slice(&f.rgba[i..i + w * 4]);
    }
    Frame { w, h, rgba, seq: f.seq }
}

/// BGRA rows (with padding) to tight RGBA.
pub fn bgra_to_rgba(src: &[u8], w: usize, h: usize, stride: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &src[y * stride..y * stride + w * 4];
        for p in row.chunks_exact(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    out
}

struct Handler {
    frames: FrameSlot,
    level: Level,
}

impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, s: CMSampleBuffer, t: SCStreamOutputType) {
        match t {
            SCStreamOutputType::Screen => {
                let Some(pb) = s.pixel_buffer() else { return };
                let Ok(g) = pb.lock_read_only() else { return };
                let (w, h, stride) = (g.width(), g.height(), g.bytes_per_row());
                // SAFETY: the buffer stays locked while we copy it.
                let Some(data) = (unsafe { g.as_slice() }) else { return };
                if w == 0 || h == 0 || data.len() < stride * h {
                    return;
                }
                self.frames.put(w, h, bgra_to_rgba(data, w, h, stride));
            }
            SCStreamOutputType::Audio => {
                let Ok(list) = s.audio_buffer_list() else { return };
                for b in list.iter() {
                    let d = b.data();
                    self.level.push(d.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])));
                }
            }
            _ => {}
        }
    }
}

/// A small, low frame rate capture of a display or window, plus its sound level.
pub struct ScreenPreview {
    stream: SCStream,
    pub frames: FrameSlot,
    pub level: Level,
    pub source: Source,
    pub system_audio: bool,
}

impl ScreenPreview {
    pub fn start(source: &Source, system_audio: bool) -> Result<Self, String> {
        let e = |x: SCError| format!("Screen preview: {x:?}");
        let (filter, w, h) = content_filter(source)?;
        let k = (PREVIEW_MAX / w.max(h)).min(1.0);
        let cfg = SCStreamConfiguration::new()
            .with_width(((w * k) as u32).max(2) & !1)
            .with_height(((h * k) as u32).max(2) & !1)
            .with_fps(12)
            .with_queue_depth(3)
            .with_shows_cursor(true)
            .with_captures_audio(system_audio)
            .with_excludes_current_process_audio(true);
        let frames = FrameSlot::default();
        let level = Level::default();
        let mut stream = SCStream::new(&filter, &cfg).map_err(e)?;
        let h1 = Handler { frames: frames.clone(), level: level.clone() };
        stream.add_output_handler(h1, SCStreamOutputType::Screen).map_err(e)?;
        if system_audio {
            let h2 = Handler { frames: frames.clone(), level: level.clone() };
            stream.add_output_handler(h2, SCStreamOutputType::Audio).map_err(e)?;
        }
        stream.start_capture().map_err(e)?;
        Ok(Self { stream, frames, level, source: source.clone(), system_audio })
    }
}

impl Drop for ScreenPreview {
    fn drop(&mut self) {
        let _ = self.stream.stop_capture();
    }
}

/// Microphone level, read straight from the input device.
pub struct MicMeter {
    _stream: rodio::cpal::Stream,
    pub level: Level,
    pub name: String,
}

impl MicMeter {
    pub fn start(name: &str) -> Result<Self, String> {
        let host = rodio::cpal::default_host();
        let dev = host
            .input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.description().map(|x| x.name() == name).unwrap_or(false))
            .ok_or_else(|| format!("Microphone {name} not found"))?;
        let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
        let level = Level::default();
        let l = level.clone();
        let stream = match cfg.sample_format() {
            rodio::cpal::SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(
                cfg.config(),
                move |d, _| l.push(d.iter().copied()),
                |_| {},
                None,
            ),
            rodio::cpal::SampleFormat::I16 => dev.build_input_stream::<i16, _, _>(
                cfg.config(),
                move |d, _| l.push(d.iter().map(|s| *s as f32 / 32768.0)),
                |_| {},
                None,
            ),
            rodio::cpal::SampleFormat::I32 => dev.build_input_stream::<i32, _, _>(
                cfg.config(),
                move |d, _| l.push(d.iter().map(|s| *s as f32 / 2147483648.0)),
                |_| {},
                None,
            ),
            f => return Err(format!("Unsupported mic format {f:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, level, name: name.to_string() })
    }
}
