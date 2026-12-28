//! Preview: frame-by-frame video decode per clip, audio mix streamed to the speakers.

use crate::graph::{self, f};
use crate::media::decode_frame;
use crate::model::{Clip, MediaItem, MediaKind, Project, TrackKind, FPS};
use rodio::buffer::SamplesBuffer;
use rodio::mixer::Mixer;
use rodio::Player;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::num::NonZero;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// A decoded frame of one video track, placed at (x, y) in the frame. Empty
/// `rgba` means nothing shows on that track.
pub struct VFrame {
    pub t: f64,
    pub w: u32,
    pub h: u32,
    pub x: i32,
    pub y: i32,
    pub rgba: Vec<u8>,
}

/// Frames waiting for their time.
struct FrameQueue {
    rx: Receiver<VFrame>,
    pending: Option<VFrame>,
}

impl FrameQueue {
    fn poll(&mut self, now: f64) -> Option<VFrame> {
        let mut out = None;
        loop {
            let next = match self.pending.take() {
                Some(fr) => fr,
                None => match self.rx.try_recv() {
                    Ok(fr) => fr,
                    Err(_) => break,
                },
            };
            if next.t <= now + 0.5 / FPS {
                out = Some(next);
            } else {
                self.pending = Some(next);
                break;
            }
        }
        out
    }
}

pub struct Playback {
    pub t0: f64,
    /// One queue per video track, bottom layer first.
    layers: Vec<FrameQueue>,
    stop: Arc<AtomicBool>,
    created: Instant,
    audio_start: Arc<Mutex<Option<Instant>>>,
    player: Option<Arc<Player>>,
    /// Video tracks that have their first picture ready. The clock waits for
    /// all of them, so a slow track never shows what is under it.
    ready: Arc<AtomicUsize>,
    video_start: Option<Instant>,
}

/// Indexes of the video tracks, bottom layer first.
pub fn video_tracks(p: &Project) -> Vec<usize> {
    p.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Video).map(|(i, _)| i).collect()
}

impl Playback {
    pub fn start(p: Project, t0: f64, w: u32, h: u32, mixer: Option<&Mixer>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let ready = Arc::new(AtomicUsize::new(0));
        let mut layers = vec![];
        for ti in video_tracks(&p) {
            let (tx, rx) = mpsc::sync_channel(8);
            layers.push(FrameQueue { rx, pending: None });
            if p.tracks[ti].off {
                let _ = tx.try_send(hidden(t0));
                ready.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let p = p.clone();
            let out = Out { tx, stop: stop.clone(), ready: Some(ready.clone()), gap: None };
            thread::spawn(move || track_thread(p, ti, t0, w, h, out));
        }
        let tracks = layers.len();
        let audio_start = Arc::new(Mutex::new(None));
        let player = mixer.map(|m| Arc::new(Player::connect_new(m)));
        if let Some(pl) = &player {
            let pl = pl.clone();
            let stop = stop.clone();
            let started = audio_start.clone();
            let ready = ready.clone();
            thread::spawn(move || audio_thread(p, t0, pl, stop, started, ready, tracks));
        }
        Self { t0, layers, stop, created: Instant::now(), audio_start, player, ready, video_start: None }
    }

    fn video_ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed) >= self.layers.len() || self.created.elapsed() > READY_WAIT
    }

    /// Current timeline time. Starts once every video track has its first
    /// picture, and waits briefly for audio so both start together.
    pub fn now(&mut self) -> f64 {
        if let Some(s) = *self.audio_start.lock().unwrap() {
            return self.t0 + s.elapsed().as_secs_f64();
        }
        if !self.video_ready() {
            return self.t0;
        }
        let vs = *self.video_start.get_or_insert_with(Instant::now);
        let wait = if self.player.is_some() { 0.4 } else { 0.0 };
        self.t0 + (vs.elapsed().as_secs_f64() - wait).max(0.0)
    }

    /// Per video track, the latest frame due by now, if a new one is due.
    pub fn poll(&mut self) -> Vec<Option<VFrame>> {
        let now = self.now();
        self.layers.iter_mut().map(|q| q.poll(now)).collect()
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = &self.player {
            p.stop();
        }
    }
}

fn hidden(t: f64) -> VFrame {
    VFrame { t, w: 0, h: 0, x: 0, y: 0, rgba: vec![] }
}

/// The longest the clock waits for a slow track's first picture.
const READY_WAIT: Duration = Duration::from_secs(3);

/// Where one track's frames go.
struct Out {
    tx: SyncSender<VFrame>,
    stop: Arc<AtomicBool>,
    /// Counted once, at the track's first picture.
    ready: Option<Arc<AtomicUsize>>,
    /// Nothing shows from this time on, unless a picture follows right away.
    gap: Option<f64>,
}

impl Out {
    /// Sends a picture, first the pending empty frame if there is time
    /// between them; false when playback stopped.
    fn frame(&mut self, fr: VFrame) -> bool {
        if let Some(g) = self.gap.take() {
            if fr.t > g + 0.5 / FPS && !send(&self.tx, hidden(g), &self.stop) {
                return false;
            }
        }
        if !send(&self.tx, fr, &self.stop) {
            return false;
        }
        if let Some(r) = self.ready.take() {
            r.fetch_add(1, Ordering::Relaxed);
        }
        true
    }

    /// Nothing shows from `t` on.
    fn hide(&mut self, t: f64) {
        self.gap = Some(t);
    }

    /// Sends what is still pending at the end of the track.
    fn finish(mut self) {
        if let Some(g) = self.gap.take() {
            let _ = send(&self.tx, hidden(g), &self.stop);
        }
        if let Some(r) = self.ready.take() {
            r.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn send(tx: &SyncSender<VFrame>, mut fr: VFrame, stop: &AtomicBool) -> bool {
    loop {
        match tx.try_send(fr) {
            Ok(()) => return true,
            Err(TrySendError::Full(x)) => {
                if stop.load(Ordering::Relaxed) {
                    return false;
                }
                fr = x;
                thread::sleep(Duration::from_millis(5));
            }
            Err(TrySendError::Disconnected(_)) => return false,
        }
    }
}

fn kill(mut c: Child) {
    let _ = c.kill();
    let _ = c.wait();
}

fn decoder(c: &Clip, m: &MediaItem, cw: u32, ch: u32, offset: f64) -> Option<Child> {
    Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin"])
        .args(graph::clip_input(c, m, offset))
        .args(["-vf", &graph::video_chain(c, m, cw, ch, offset)])
        .args(["-an", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn piece_decoder(pc: &graph::Piece, tail: &str) -> Option<Child> {
    Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin"])
        .args(pc.inputs.concat())
        .args(["-filter_complex", &format!("{}{tail}[o]", pc.filter), "-map", "[o]"])
        .args(["-an", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// Where a piece rendered ahead for a w x h preview is kept.
pub fn piece_file(pc: &graph::Piece, w: u32, h: u32) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut k = std::collections::hash_map::DefaultHasher::new();
    (&pc.inputs, &pc.filter, w, h).hash(&mut k);
    pieces_dir().join(format!("{:016x}.mkv", k.finish()))
}

fn pieces_dir() -> PathBuf {
    std::env::temp_dir().join("rustycutter-pieces")
}

fn file_decoder(f: &Path) -> Option<Child> {
    Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(f)
        .args(["-an", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// Bumped by every `prepare`, so a worker with older work stops.
static PREPARE_GEN: AtomicUsize = AtomicUsize::new(0);

/// Renders the transitions of `p` for a w x h preview in the background, one
/// at a time, so playback reads them from a file instead of decoding two
/// videos at once (too slow for big camera files). Already rendered ones are
/// skipped; a newer call takes over.
pub fn prepare(p: &Project, w: u32, h: u32) {
    let mut todo = vec![];
    for ti in video_tracks(p) {
        let track = &p.tracks[ti];
        if track.off {
            continue;
        }
        for c in &track.clips {
            for pc in [graph::transition_piece(p, track, c, w, h, 0), graph::out_piece(p, track, c, w, h, 0)].into_iter().flatten() {
                let f = piece_file(&pc, w, h);
                if !f.exists() {
                    todo.push((pc, f));
                }
            }
        }
    }
    let gen = PREPARE_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    if todo.is_empty() {
        return;
    }
    thread::spawn(move || {
        let _ = std::fs::create_dir_all(pieces_dir());
        // Pieces nobody played for a few days go.
        let old = std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        for e in std::fs::read_dir(pieces_dir()).into_iter().flatten().flatten() {
            if e.metadata().and_then(|m| m.accessed()).map(|t| t < old).unwrap_or(false) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        for (pc, f) in todo {
            if PREPARE_GEN.load(Ordering::Relaxed) != gen {
                return;
            }
            if f.exists() {
                continue;
            }
            let tmp = f.with_extension("part.mkv");
            let ok = Command::new("ffmpeg")
                .args(["-v", "error", "-nostdin", "-y"])
                .args(pc.inputs.concat())
                .args(["-filter_complex", &format!("{}[o]", pc.filter), "-map", "[o]"])
                .args(["-an", "-c:v", "png", "-compression_level", "1", "-pix_fmt", "rgba"])
                .arg(&tmp)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                let _ = std::fs::rename(&tmp, &f);
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    });
}

/// Frames of one video track from `t0` on, at each clip's own size and place
/// in a w x h frame. Gaps send an empty frame.
fn track_thread(p: Project, ti: usize, t0: f64, w: u32, h: u32, mut out: Out) {
    if track_frames(&p, ti, t0, w, h, &mut out) {
        out.finish();
    }
}

/// False when playback stopped.
fn track_frames(p: &Project, ti: usize, t0: f64, w: u32, h: u32, out: &mut Out) -> bool {
    let mut clips: Vec<Clip> = p.tracks[ti].clips.iter().filter(|c| c.end() > t0).cloned().collect();
    clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    out.hide(t0);
    for c in clips {
        let Some(m) = p.media(c.media) else { continue };
        if m.kind == MediaKind::Audio {
            continue;
        }
        let track = &p.tracks[ti];
        // The transition into it, as whole frames.
        if let Some(pc) = graph::transition_piece(p, track, &c, w, h, 0) {
            if !play_piece(&pc, t0, w, h, out) {
                return false;
            }
        }
        // Then the part shown on its own, up to the next transition.
        let (from, to) = track.solo_part(&c);
        let o = (t0 - c.start).max(from);
        let frames = ((to - o) * FPS).round() as i64;
        if frames > 0 {
            let (cw, ch, x, y) = c.place(m, w, h);
            let Some(mut child) = decoder(&c, m, cw, ch, o) else { return false };
            let mut rd = child.stdout.take().unwrap();
            for k in 0..frames {
                let mut buf = vec![0u8; (cw * ch * 4) as usize];
                if rd.read_exact(&mut buf).is_err() {
                    break;
                }
                let t = c.start + o + k as f64 / FPS;
                if !out.frame(VFrame { t, w: cw, h: ch, x, y, rgba: buf }) {
                    kill(child);
                    return false;
                }
            }
            kill(child);
        }
        out.hide(c.start + to);
        // The way out when nothing follows it.
        if let Some(pc) = graph::out_piece(p, track, &c, w, h, 0) {
            if !play_piece(&pc, t0, w, h, out) {
                return false;
            }
            out.hide(pc.start + pc.duration);
        }
    }
    true
}

/// Sends the frames of a piece from `t0` on; false when playback stopped.
fn play_piece(pc: &graph::Piece, t0: f64, w: u32, h: u32, out: &mut Out) -> bool {
    if t0 >= pc.start + pc.duration {
        return true;
    }
    let cached = piece_file(pc, w, h);
    let child = if cached.exists() { file_decoder(&cached) } else { piece_decoder(pc, "") };
    let Some(mut child) = child else { return false };
    let mut rd = child.stdout.take().unwrap();
    let mut k = 0u64;
    loop {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        if rd.read_exact(&mut buf).is_err() {
            break;
        }
        let t = pc.start + k as f64 / FPS;
        k += 1;
        if t < t0 - 0.5 / FPS {
            continue;
        }
        if !out.frame(VFrame { t, w, h, x: 0, y: 0, rgba: buf }) {
            kill(child);
            return false;
        }
    }
    kill(child);
    true
}

fn audio_thread(
    p: Project,
    t0: f64,
    player: Arc<Player>,
    stop: Arc<AtomicBool>,
    started: Arc<Mutex<Option<Instant>>>,
    ready: Arc<AtomicUsize>,
    tracks: usize,
) {
    let g = graph::build(&p, None, &[], None);
    let child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin"])
        .args(&g.inputs)
        .args(["-filter_complex", &g.filter, "-map", &g.aout])
        .args(["-ss", &f(t0), "-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return };
    let mut out = child.stdout.take().unwrap();
    // 0.1 s chunks.
    let chunk = 48000 / 10 * 2 * 4;
    let mut first = true;
    while !stop.load(Ordering::Relaxed) {
        let mut buf = vec![0u8; chunk];
        let mut got = 0;
        while got < chunk {
            match out.read(&mut buf[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        if got < 8 {
            break;
        }
        let samples: Vec<f32> = buf[..got - got % 8]
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        if first {
            // Sound starts with the pictures.
            let t = Instant::now();
            while ready.load(Ordering::Relaxed) < tracks && t.elapsed() < READY_WAIT && !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(5));
            }
        }
        player.append(SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(48000).unwrap(),
            samples,
        ));
        if first {
            first = false;
            *started.lock().unwrap() = Some(Instant::now());
        }
        while player.len() > 10 && !stop.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
        }
    }
    kill(child);
}

/// Background worker that decodes single frames for scrubbing. Only the latest request counts.
pub struct Scrubbed {
    /// One per video track, bottom layer first; None shows nothing.
    pub layers: Vec<Option<VFrame>>,
}

pub struct Scrubber {
    tx: Sender<(Project, f64, u32, u32)>,
    rx: Receiver<Scrubbed>,
    pub busy: bool,
}

impl Scrubber {
    pub fn new() -> Self {
        let (tx, req_rx) = mpsc::channel::<(Project, f64, u32, u32)>();
        let (res_tx, rx) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(mut req) = req_rx.recv() {
                while let Ok(r) = req_rx.try_recv() {
                    req = r;
                }
                let (p, t, w, h) = req;
                let layers = video_tracks(&p).into_iter().map(|ti| frame_at(&p, ti, t, w, h)).collect();
                if res_tx.send(Scrubbed { layers }).is_err() {
                    return;
                }
            }
        });
        Self { tx, rx, busy: false }
    }

    pub fn request(&mut self, p: Project, t: f64, w: u32, h: u32) {
        self.busy = true;
        let _ = self.tx.send((p, t, w, h));
    }

    pub fn poll(&mut self) -> Option<Scrubbed> {
        let mut last = None;
        while let Ok(fr) = self.rx.try_recv() {
            last = Some(fr);
        }
        if last.is_some() {
            self.busy = false;
        }
        last
    }
}

/// The picture of track `ti` at time `t`.
pub fn frame_at(p: &Project, ti: usize, t: f64, w: u32, h: u32) -> Option<VFrame> {
    let track = &p.tracks[ti];
    if track.off {
        return None;
    }
    let piece = track
        .transition_at(t)
        .and_then(|c| graph::transition_piece(p, track, c, w, h, 0))
        .or_else(|| track.out_at(t).and_then(|c| graph::out_piece(p, track, c, w, h, 0)));
    if let Some(pc) = piece {
        let o = t - pc.start;
        let mut child = piece_decoder(&pc, &format!(",trim=start={},setpts=PTS-STARTPTS", graph::f(o)))?;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let ok = child.stdout.as_mut()?.read_exact(&mut rgba).is_ok();
        kill(child);
        return ok.then_some(VFrame { t, w, h, x: 0, y: 0, rgba });
    }
    let c = track.clip_at(t)?;
    let m = p.media(c.media)?;
    if m.kind == MediaKind::Audio {
        return None;
    }
    let o = t - c.start;
    let (cw, ch, x, y) = c.place(m, w, h);
    let rgba = decode_frame(&graph::clip_input(c, m, o), &graph::video_chain(c, m, cw, ch, o), cw, ch)?;
    Some(VFrame { t, w: cw, h: ch, x, y, rgba })
}
