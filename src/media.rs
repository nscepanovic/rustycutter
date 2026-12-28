use crate::model::{MediaItem, MediaKind, IMAGE_DEFAULT_SECS};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "heic", "gif"];

pub fn probe(path: &Path, id: u64) -> Result<MediaItem, String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries"])
        .arg("format=duration:stream=codec_type,width,height")
        .args(["-of", "json"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe not found: {e}"))?;
    if !out.status.success() {
        return Err(format!("Cannot read {}", path.display()));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe output: {e}"))?;

    let mut width = 0;
    let mut height = 0;
    let mut has_video = false;
    let mut has_audio = false;
    for s in v["streams"].as_array().into_iter().flatten() {
        match s["codec_type"].as_str() {
            Some("video") if !has_video => {
                has_video = true;
                width = s["width"].as_u64().unwrap_or(0) as u32;
                height = s["height"].as_u64().unwrap_or(0) as u32;
            }
            Some("audio") => has_audio = true,
            _ => {}
        }
    }
    let duration: f64 = v["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse().ok())
        .unwrap_or(0.0);

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = if IMAGE_EXT.contains(&ext.as_str()) {
        MediaKind::Image
    } else if has_video && duration > 0.0 {
        MediaKind::Video
    } else if has_audio {
        MediaKind::Audio
    } else if has_video {
        MediaKind::Image
    } else {
        return Err(format!("No video or audio in {}", path.display()));
    };

    Ok(MediaItem {
        id,
        path: path.to_path_buf(),
        kind,
        duration: if kind == MediaKind::Image { IMAGE_DEFAULT_SECS } else { duration },
        width,
        height,
        has_audio: has_audio && kind != MediaKind::Image,
        crop: None,
    })
}

/// Fit-and-pad scale filter to exactly w x h.
pub fn fit_filter(w: u32, h: u32) -> String {
    format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,\
         pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1"
    )
}

/// Decode one RGBA frame of exactly w x h. `vf` is applied after the input.
pub fn decode_frame(input_args: &[String], vf: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin"])
        .args(input_args)
        .args(["-vf", vf, "-frames:v", "1", "-an", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let ok = child.stdout.as_mut()?.read_exact(&mut buf).is_ok();
    let _ = child.kill();
    let _ = child.wait();
    ok.then_some(buf)
}

pub const THUMB_W: u32 = 160;
pub const THUMB_H: u32 = 90;

pub fn thumbnail(m: &MediaItem) -> Option<Vec<u8>> {
    let path = m.path.to_string_lossy().to_string();
    let args: Vec<String> = match m.kind {
        MediaKind::Audio => return None,
        MediaKind::Image => vec!["-i".into(), path],
        MediaKind::Video => {
            let at = (m.duration / 2.0).min(1.0);
            vec!["-ss".into(), format!("{at:.3}"), "-i".into(), path]
        }
    };
    let vf = format!("{}{}", m.crop_vf(), fit_filter(THUMB_W, THUMB_H));
    decode_frame(&args, &vf, THUMB_W, THUMB_H)
}

/// Black bars around the picture, as a crop (w, h, x, y). None when there are none worth cutting.
pub fn detect_crop(m: &MediaItem) -> Option<[u32; 4]> {
    let at = (m.duration / 2.0).min(1.0);
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-ss", &format!("{at:.3}"), "-t", "2", "-i"])
        .arg(&m.path)
        .args(["-vf", "cropdetect=round=2", "-an", "-f", "null", "-"])
        .output()
        .ok()?;
    let log = String::from_utf8_lossy(&out.stderr);
    let last = log.lines().rev().find_map(|l| l.split("crop=").nth(1))?;
    let v: Vec<u32> = last.trim().split(':').filter_map(|x| x.parse().ok()).collect();
    let [w, h, x, y] = v[..] else { return None };
    // Only cut real bars: at least 5% off one side pair, and keep a sane picture.
    let cut = w * 100 < m.width * 95 || h * 100 < m.height * 95;
    (cut && w >= 64 && h >= 64).then_some([w, h, x, y])
}

/// Small frames across a video for the timeline, one every `step` seconds.
pub struct Strip {
    pub step: f64,
    pub w: u32,
    pub h: u32,
    pub frames: Vec<Vec<u8>>,
}

/// Height of a filmstrip frame in pixels.
pub const STRIP_H: u32 = 72;
/// Most frames kept per video.
const STRIP_MAX: f64 = 400.0;

/// Decodes only keyframes, so even long recordings take a few seconds.
pub fn filmstrip(m: &MediaItem) -> Option<Strip> {
    if m.kind != MediaKind::Video || m.duration <= 0.0 || m.height == 0 {
        return None;
    }
    let h = STRIP_H;
    let w = (((h as f64 * m.width as f64 / m.height as f64) / 2.0).round() as u32 * 2).clamp(32, 256);
    let step = (m.duration / STRIP_MAX).max(1.0);
    let vf = format!("{}fps=1/{step:.3},scale={w}:{h},setsar=1", m.crop_vf());
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-skip_frame", "nokey", "-i"])
        .arg(&m.path)
        .args(["-vf", &vf, "-an", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let size = (w * h * 4) as usize;
    let frames: Vec<Vec<u8>> = out.stdout.chunks_exact(size).map(|c| c.to_vec()).collect();
    (!frames.is_empty()).then_some(Strip { step, w, h, frames })
}
