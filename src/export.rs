//! Renders the project to an MP4 with ffmpeg in a background thread.

use crate::graph::{self, f, TextOverlay};
use crate::model::Project;
use crate::textimg;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone)]
pub enum ExportState {
    Running(f32),
    Done(PathBuf),
    Failed(String),
}

pub fn start(p: Project, short: u32, out: PathBuf) -> Arc<Mutex<ExportState>> {
    let state = Arc::new(Mutex::new(ExportState::Running(0.0)));
    let s = state.clone();
    thread::spawn(move || {
        let r = run(&p, short, &out, &s);
        *s.lock().unwrap() = match r {
            Ok(()) => ExportState::Done(out),
            Err(e) => ExportState::Failed(e),
        };
    });
    state
}

fn run(p: &Project, short: u32, out: &PathBuf, state: &Mutex<ExportState>) -> Result<(), String> {
    let (w, h) = p.aspect.size(short);
    let tmp = std::env::temp_dir().join(format!("rustycutter-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;

    let mut texts = vec![];
    for (i, t) in p.texts.iter().enumerate() {
        if t.text.trim().is_empty() || p.texts_hidden {
            continue;
        }
        let (tw, th, rgba) = textimg::render(t, short)
            .ok_or_else(|| format!("Font not found: {}", textimg::FONT_PATH))?;
        let png = tmp.join(format!("text{i}.png"));
        image::save_buffer(&png, &rgba, tw, th, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        texts.push(TextOverlay {
            png,
            x: (t.x * w as f32 - tw as f32 / 2.0).round() as i32,
            y: (t.y * h as f32 - th as f32 / 2.0).round() as i32,
            start: t.start,
            end: t.end(),
        });
    }

    let caps = crate::captions::export_track(p, w, h, &tmp)?;
    let g = graph::build(p, Some((w, h)), &texts, caps.as_ref());
    let log = tmp.join("ffmpeg.log");
    let log_file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let mut child = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-nostdin"])
        .args(&g.inputs)
        .args(["-filter_complex", &g.filter])
        .args(["-map", g.vout.as_deref().unwrap(), "-map", &g.aout])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-b:a", "192k", "-t", &f(g.duration)])
        .args(["-movflags", "+faststart", "-progress", "pipe:1", "-nostats"])
        .arg(out)
        .stdout(Stdio::piped())
        .stderr(log_file)
        .spawn()
        .map_err(|e| format!("ffmpeg not found: {e}"))?;

    let stdout = child.stdout.take().unwrap();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(us) = line.strip_prefix("out_time_us=") {
            if let Ok(us) = us.trim().parse::<f64>() {
                let pr = (us / 1e6 / g.duration).clamp(0.0, 1.0) as f32;
                *state.lock().unwrap() = ExportState::Running(pr);
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&tmp);
    if status.success() {
        Ok(())
    } else {
        let tail: String = err.chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
        Err(format!("ffmpeg failed: {tail}"))
    }
}
