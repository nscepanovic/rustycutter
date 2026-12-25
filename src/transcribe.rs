//! Speech to text with whisper.cpp (built into the app). Models are downloaded once
//! into ~/Library/Application Support/Rusty Cutter/models.

use crate::graph;
use crate::model::{Project, Word};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone)]
pub enum Job {
    Running(String, f32),
    /// Words on timeline time; empty after a download.
    Done(Vec<Word>),
    Failed(String),
}

pub type Handle = Arc<Mutex<Job>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpeechModel {
    Base,
    Small,
    Turbo,
}

impl SpeechModel {
    pub const ALL: [SpeechModel; 3] = [SpeechModel::Base, SpeechModel::Small, SpeechModel::Turbo];

    pub fn label(self) -> &'static str {
        match self {
            SpeechModel::Base => "Fast (150 MB)",
            SpeechModel::Small => "Better (490 MB)",
            SpeechModel::Turbo => "Best (570 MB, slower)",
        }
    }

    fn file(self) -> &'static str {
        match self {
            SpeechModel::Base => "ggml-base.bin",
            SpeechModel::Small => "ggml-small.bin",
            SpeechModel::Turbo => "ggml-large-v3-turbo-q5_0.bin",
        }
    }

    pub fn path(self) -> PathBuf {
        models_dir().join(self.file())
    }

    pub fn installed(self) -> bool {
        self.path().exists()
    }
}

/// Languages offered in the UI: (whisper code, name).
pub const LANGUAGES: [(&str, &str); 9] = [
    ("auto", "Detect"),
    ("sr", "Serbian"),
    ("hr", "Croatian"),
    ("bs", "Bosnian"),
    ("en", "English"),
    ("de", "German"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("it", "Italian"),
];

pub fn models_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/Application Support/Rusty Cutter/models")
}

fn set(h: &Handle, j: Job) {
    *h.lock().unwrap() = j;
}

/// Downloads a model with curl, reporting progress from the file size.
pub fn download(model: SpeechModel) -> Handle {
    let h: Handle = Arc::new(Mutex::new(Job::Running("Downloading…".into(), 0.0)));
    let s = h.clone();
    thread::spawn(move || {
        let r = (|| -> Result<(), String> {
            let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", model.file());
            std::fs::create_dir_all(models_dir()).map_err(|e| e.to_string())?;
            let part = model.path().with_extension("part");
            let head = Command::new("curl").args(["-sIL", &url]).output().map_err(|e| e.to_string())?;
            let total: u64 = String::from_utf8_lossy(&head.stdout)
                .lines()
                .filter_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string()))
                .filter_map(|v| v.parse().ok())
                .last()
                .unwrap_or(0);
            let mut child = Command::new("curl")
                .args(["-sfL", "-o"])
                .arg(&part)
                .arg(&url)
                .spawn()
                .map_err(|e| format!("curl not found: {e}"))?;
            loop {
                if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
                    if !st.success() {
                        let _ = std::fs::remove_file(&part);
                        return Err("Download failed. Check the internet connection.".into());
                    }
                    break;
                }
                let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                let pr = if total > 0 { got as f32 / total as f32 } else { 0.0 };
                set(&s, Job::Running(format!("Downloading… {} MB", got / 1_000_000), pr));
                thread::sleep(std::time::Duration::from_millis(250));
            }
            let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if total > 0 && got != total {
                let _ = std::fs::remove_file(&part);
                return Err("Download incomplete, try again.".into());
            }
            std::fs::rename(&part, model.path()).map_err(|e| e.to_string())
        })();
        set(&s, match r {
            Ok(()) => Job::Done(vec![]),
            Err(e) => Job::Failed(e),
        });
    });
    h
}

/// The timeline's mixed sound as 16 kHz mono samples, what whisper wants.
fn timeline_audio(p: &Project) -> Result<Vec<f32>, String> {
    let g = graph::build(p, None, &[], None);
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin"])
        .args(&g.inputs)
        .args(["-filter_complex", &g.filter, "-map", &g.aout])
        .args(["-ac", "1", "-ar", "16000", "-f", "f32le", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg not found: {e}"))?;
    let mut bytes = vec![];
    child.stdout.take().unwrap().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    Ok(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

/// Turns the whole timeline's speech into words.
pub fn start(p: Project, model: SpeechModel, lang: &'static str) -> Handle {
    let h: Handle = Arc::new(Mutex::new(Job::Running("Reading the sound…".into(), 0.0)));
    let s = h.clone();
    thread::spawn(move || {
        let r = run(&p, model, lang, &s);
        set(&s, match r {
            Ok(w) => Job::Done(w),
            Err(e) => Job::Failed(e),
        });
    });
    h
}

fn run(p: &Project, model: SpeechModel, lang: &str, h: &Handle) -> Result<Vec<Word>, String> {
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

    let audio = timeline_audio(p)?;
    if audio.len() < 16000 / 2 {
        return Err("The timeline has no sound to caption.".into());
    }
    set(h, Job::Running("Loading the speech model…".into(), 0.0));
    static HOOKS: std::sync::Once = std::sync::Once::new();
    HOOKS.call_once(whisper_rs::install_logging_hooks);
    let ctx = WhisperContext::new_with_params(model.path(), WhisperContextParameters::default())
        .map_err(|e| format!("Could not load the speech model: {e}"))?;
    let mut state = ctx.create_state().map_err(|e| e.to_string())?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let threads = thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    params.set_n_threads(threads as i32);
    params.set_language(Some(lang));
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    // Per-token times; words are built from tokens below.
    params.set_token_timestamps(true);
    let ph = h.clone();
    params.set_progress_callback_safe(move |pc: i32| {
        set(&ph, Job::Running("Listening…".into(), pc as f32 / 100.0));
    });
    set(h, Job::Running("Listening…".into(), 0.0));
    state.full(params, &audio).map_err(|e| format!("Speech recognition failed: {e}"))?;

    // A token starting with a space starts a new word; others continue it.
    let mut words: Vec<Word> = vec![];
    for seg in state.as_iter() {
        let mut new_word = true;
        for i in 0..seg.n_tokens() {
            let Some(tok) = seg.get_token(i) else { continue };
            let text = tok.to_str_lossy().map(|t| t.to_string()).unwrap_or_default();
            if text.starts_with("[_") || text.starts_with("<|") || text.is_empty() {
                continue;
            }
            let d = tok.token_data();
            let (t0, t1) = (d.t0 as f64 / 100.0, d.t1 as f64 / 100.0);
            let punct = text.trim().chars().all(|c| !c.is_alphanumeric());
            if (text.starts_with(' ') || new_word) && !punct || words.is_empty() {
                words.push(Word { start: t0, end: t1.max(t0), text: text.trim().to_string(), brk: false });
            } else if let Some(w) = words.last_mut() {
                w.text.push_str(text.trim());
                w.end = w.end.max(t1);
            }
            new_word = false;
        }
    }
    // Drop markers like [Music] or (applause) and empty words.
    words.retain(|w| {
        let t = &w.text;
        !(t.is_empty() || (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')))
    });
    for w in words.iter_mut() {
        w.end = w.end.max(w.start + 0.05);
    }
    if words.is_empty() {
        return Err("No speech found.".into());
    }
    tighten(&mut words, &audio);
    Ok(words)
}

/// Whisper stretches words over the silence around them (the first word often
/// starts at 0). Moves each word's start and end onto where there is sound.
fn tighten(words: &mut [Word], audio: &[f32]) {
    const HOP: usize = 160; // 10 ms at 16 kHz
    let rms: Vec<f32> = audio
        .chunks(HOP)
        .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let loud = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
    let thr = (loud * 0.08).max(1e-4);
    let frame = |t: f64| ((t * 100.0).max(0.0) as usize).min(rms.len().saturating_sub(1));
    for k in 0..words.len() {
        let next = words.get(k + 1).map(|n| n.start);
        let w = &mut words[k];
        let (a, b) = (frame(w.start), frame(w.end));
        if b <= a {
            continue;
        }
        // Sound after a silence often begins past the word's window, up to the next word.
        let reach = (b.max(next.map(frame).unwrap_or(b)) + 25).min(rms.len());
        if let Some(i) = (a..reach).find(|&i| rms[i] > thr) {
            let mut s = (i as f64 / 100.0 - 0.03).max(w.start);
            if let Some(n) = next {
                s = s.min((n - 0.05).max(w.start));
            }
            w.start = s;
        }
        if let Some(i) = (a..b).rev().find(|&i| rms[i] > thr) {
            w.end = ((i + 1) as f64 / 100.0 + 0.05).min(w.end);
        }
        w.end = w.end.max(w.start + 0.05);
    }
    // A word squeezed to almost nothing (it came after a pause) shares the time
    // with the next word by letter count.
    for i in 0..words.len().saturating_sub(1) {
        let (a, b) = (&words[i], &words[i + 1]);
        if a.end - a.start < 0.12 && b.start - a.end < 0.1 {
            let la = a.text.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f64;
            let lb = b.text.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f64;
            let cut = a.start + (b.end - a.start) * la / (la + lb);
            words[i].end = cut;
            words[i + 1].start = cut;
        }
    }
}
