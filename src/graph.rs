//! Builds ffmpeg command lines from a project: export, audio preview, preview segments.

use crate::model::{Clip, MediaItem, MediaKind, Project, Track, TrackKind, FPS};
use std::path::PathBuf;

pub fn f(x: f64) -> String {
    format!("{x:.3}")
}

/// A text rendered to a PNG, placed in the frame.
pub struct TextOverlay {
    pub png: PathBuf,
    pub x: i32,
    pub y: i32,
    pub start: f64,
    pub end: f64,
}

/// Captions as one image sequence (ffconcat list) over a band of the frame starting at `y`.
pub struct CaptionTrack {
    pub list: PathBuf,
    pub y: i32,
}

pub struct Graph {
    pub inputs: Vec<String>,
    pub filter: String,
    pub vout: Option<String>,
    pub aout: String,
    pub duration: f64,
}

/// Input args for a clip, starting `offset` seconds (timeline) into it.
pub fn clip_input(c: &Clip, m: &MediaItem, offset: f64) -> Vec<String> {
    let path = m.path.to_string_lossy().to_string();
    let rest = (c.duration() - offset).max(0.01);
    match m.kind {
        MediaKind::Image => vec!["-loop".into(), "1".into(), "-framerate".into(), f(FPS), "-t".into(), f(rest), "-i".into(), path],
        _ => vec!["-ss".into(), f(c.src_in + offset * c.speed), "-t".into(), f(rest * c.speed), "-i".into(), path],
    }
}

/// Picture of a clip at w x h with transparency: speed, color, fades (to
/// transparent, so a clip over black fades from black). `offset` is how far
/// into the clip the input starts.
pub fn video_chain(c: &Clip, m: &MediaItem, w: u32, h: u32, offset: f64) -> String {
    let mut s = format!("{}setpts=(PTS-STARTPTS)/{},fps={FPS},scale={w}:{h},setsar=1", m.crop_vf(), c.speed);
    if c.has_color_filter() {
        s += &format!(",eq=brightness={:.3}:contrast={:.3}:saturation={:.3}", c.brightness, c.contrast, c.saturation);
    }
    s += ",format=yuva420p";
    if c.fade_in > 0.0 && offset < 0.01 {
        s += &format!(",fade=t=in:st=0:d={}:alpha=1", f(c.fade_in));
    }
    if c.fade_out > 0.0 {
        let st = (c.duration() - c.fade_out - offset).max(0.0);
        s += &format!(",fade=t=out:st={}:d={}:alpha=1", f(st), f(c.fade_out));
    }
    s
}

/// A clip's picture moved onto a transparent w x h frame at (x, y), cut to what shows.
fn onto_frame(cw: u32, ch: u32, x: i32, y: i32, w: u32, h: u32) -> String {
    let (cx, cy) = ((-x).max(0), (-y).max(0));
    let vw = (cw as i32).min(w as i32 - x) - cx;
    let vh = (ch as i32).min(h as i32 - y) - cy;
    if vw <= 0 || vh <= 0 {
        return format!(",format=yuva444p,crop=2:2:0:0,colorchannelmixer=aa=0,pad={w}:{h}:0:0:color=black@0");
    }
    format!(",format=yuva444p,crop={vw}:{vh}:{cx}:{cy},pad={w}:{h}:{}:{}:color=black@0", x.max(0), y.max(0))
}

/// The first seconds of a clip that has a transition: the clip before it and
/// this clip mixed by ffmpeg xfade, as a full w x h picture with transparency.
pub struct Piece {
    pub inputs: Vec<Vec<String>>,
    /// Filter graph; its last chain has no output label, append one.
    pub filter: String,
    pub duration: f64,
}

/// The transition piece of clip `c` on `track`, with inputs numbered from `first`.
pub fn transition_piece(p: &Project, track: &Track, c: &Clip, w: u32, h: u32, first: usize) -> Option<Piece> {
    let kind = &c.transition.as_ref()?.kind;
    let d = c.transition_len();
    let m = p.media(c.media)?;
    if d < 1.0 / FPS || m.kind == MediaKind::Audio {
        return None;
    }
    let mut inputs = vec![];
    let mut fl = vec![];
    let before = track.clip_before(c).and_then(|a| Some((a, p.media(a.media)?))).filter(|(_, am)| am.kind != MediaKind::Audio);
    match before {
        Some((a, am)) => {
            // A little of its end, then past the cut; its last frame is held if the media stops.
            let back = a.duration().min(0.5);
            let o = a.duration() - back;
            let path = am.path.to_string_lossy().to_string();
            inputs.push(match am.kind {
                MediaKind::Image => vec!["-loop".into(), "1".into(), "-framerate".into(), f(FPS), "-t".into(), f(back + d), "-i".into(), path],
                _ => vec!["-ss".into(), f(a.src_in + o * a.speed), "-t".into(), f((back + d) * a.speed), "-i".into(), path],
            });
            let (cw, ch, x, y) = a.place(am, w, h);
            fl.push(format!(
                "[{first}:v]{},tpad=stop_mode=clone:stop_duration={},trim=start={}:duration={},setpts=PTS-STARTPTS{}[ta]",
                video_chain(a, am, cw, ch, o),
                f(d),
                f(back),
                f(d),
                onto_frame(cw, ch, x, y, w, h)
            ));
        }
        None => fl.push(format!("color=c=black@0:s={w}x{h}:r={FPS}:d={},format=yuva444p[ta]", f(d))),
    }
    let i = first + inputs.len();
    inputs.push(clip_input(c, m, 0.0));
    let (cw, ch, x, y) = c.place(m, w, h);
    fl.push(format!(
        "[{i}:v]{},trim=duration={},setpts=PTS-STARTPTS{}[tb]",
        video_chain(c, m, cw, ch, 0.0),
        f(d),
        onto_frame(cw, ch, x, y, w, h)
    ));
    fl.push(format!("[ta][tb]xfade=transition={kind}:duration={}:offset=0,format=yuva444p", f(d)));
    Some(Piece { inputs, filter: fl.join(";"), duration: d })
}

fn atempo(speed: f64) -> String {
    if (speed - 1.0).abs() < 1e-6 {
        return String::new();
    }
    let mut s = speed;
    let mut parts = vec![];
    while s > 2.0 {
        parts.push("atempo=2".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        parts.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    parts.push(format!("atempo={s:.4}"));
    format!(",{}", parts.join(","))
}

fn audio_chain(speed: f64, volume: f32, fade_in: f64, fade_out: f64, dur: f64) -> String {
    let mut s = format!(
        "asetpts=PTS-STARTPTS,aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo{},volume={:.3}",
        atempo(speed),
        volume
    );
    if fade_in > 0.0 {
        s += &format!(",afade=t=in:st=0:d={}", f(fade_in));
    }
    if fade_out > 0.0 {
        s += &format!(",afade=t=out:st={}:d={}", f((dur - fade_out).max(0.0)), f(fade_out));
    }
    s + &format!(",apad=whole_dur={d},atrim=duration={d}", d = f(dur))
}

fn silence(dur: f64) -> String {
    format!("anullsrc=r=48000:cl=stereo,atrim=duration={}", f(dur))
}

/// Full timeline graph. With `size` = None only audio is built.
pub fn build(p: &Project, size: Option<(u32, u32)>, texts: &[TextOverlay], captions: Option<&CaptionTrack>) -> Graph {
    let total = p.duration().max(0.1);
    let mut inputs: Vec<String> = vec![];
    let mut n = 0usize;
    fn push(inputs: &mut Vec<String>, n: &mut usize, args: Vec<String>) -> usize {
        inputs.extend(args);
        *n += 1;
        *n - 1
    }
    let mut fl: Vec<String> = vec![];

    // Video: black base, then every video track from the bottom layer up.
    let mut vout = None;
    if let Some((w, h)) = size {
        fl.push(format!("color=c=black:s={w}x{h}:r={FPS}:d={},format=yuv420p[base]", f(total)));
        let mut cur = "base".to_string();
        let mut k = 0;
        for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.off) {
            for c in &t.clips {
                let Some(m) = p.media(c.media) else { continue };
                if m.kind == MediaKind::Audio {
                    continue;
                }
                // The transition first, then the rest of the clip.
                let mut from = 0.0;
                if let Some(pc) = transition_piece(p, t, c, w, h, n) {
                    for args in pc.inputs {
                        push(&mut inputs, &mut n, args);
                    }
                    let filter = pc.filter.replace("[ta]", &format!("[ta{k}]")).replace("[tb]", &format!("[tb{k}]"));
                    fl.push(format!("{filter},setpts=PTS+{}/TB[tr{k}]", f(c.start)));
                    fl.push(format!(
                        "[{cur}][tr{k}]overlay=x=0:y=0:eof_action=pass:enable='between(t,{},{})'[vtr{k}]",
                        f(c.start),
                        f(c.start + pc.duration - 0.5 / FPS)
                    ));
                    cur = format!("vtr{k}");
                    from = pc.duration;
                }
                if c.duration() - from >= 1.0 / FPS {
                    let (cw, ch, x, y) = c.place(m, w, h);
                    let i = push(&mut inputs, &mut n, clip_input(c, m, from));
                    fl.push(format!("[{i}:v]{},setpts=PTS+{}/TB[c{k}]", video_chain(c, m, cw, ch, from), f(c.start + from)));
                    fl.push(format!(
                        "[{cur}][c{k}]overlay=x={x}:y={y}:eof_action=pass:enable='between(t,{},{})'[v{k}]",
                        f(c.start + from),
                        f(c.end())
                    ));
                    cur = format!("v{k}");
                }
                k += 1;
            }
        }
        for (j, t) in texts.iter().enumerate() {
            let i = push(
                &mut inputs,
                &mut n,
                vec!["-loop".into(), "1".into(), "-framerate".into(), f(FPS), "-t".into(), f(t.end), "-i".into(), t.png.to_string_lossy().to_string()],
            );
            fl.push(format!(
                "[{cur}][{i}:v]overlay=x={}:y={}:eof_action=pass:enable='between(t,{},{})'[vt{j}]",
                t.x,
                t.y,
                f(t.start),
                f(t.end)
            ));
            cur = format!("vt{j}");
        }
        if let Some(c) = captions {
            let i = push(
                &mut inputs,
                &mut n,
                vec!["-f".into(), "concat".into(), "-safe".into(), "0".into(), "-i".into(), c.list.to_string_lossy().to_string()],
            );
            fl.push(format!("[{i}:v]format=rgba,fps={FPS},setpts=PTS-STARTPTS[cap]"));
            fl.push(format!("[{cur}][cap]overlay=x=0:y={}:eof_action=pass[vcap]", c.y));
            cur = "vcap".into();
        }
        fl.push(format!("[{cur}]format=yuv420p[vout]"));
        vout = Some("[vout]".to_string());
    }

    // Audio: every clip on the audio tracks that play, delayed to its start, mixed.
    let mut mix: Vec<String> = vec![];
    for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.off) {
        for c in &t.clips {
            let Some(m) = p.media(c.media) else { continue };
            if !m.has_audio || c.volume <= 0.0 {
                continue;
            }
            let i = push(&mut inputs, &mut n, clip_input(c, m, 0.0));
            let j = mix.len();
            let ms = (c.start * 1000.0).round() as i64;
            fl.push(format!(
                "[{i}:a]{},adelay={ms}:all=1[b{j}]",
                audio_chain(c.speed, c.volume, c.fade_in, c.fade_out, c.duration())
            ));
            mix.push(format!("[b{j}]"));
        }
    }
    let tail = format!("apad=whole_dur={t},atrim=duration={t}", t = f(total));
    match mix.len() {
        0 => fl.push(format!("{}[aout]", silence(total))),
        1 => fl.push(format!("{}{tail}[aout]", mix[0])),
        k => fl.push(format!("{}amix=inputs={k}:normalize=0:duration=longest,{tail}[aout]", mix.join(""))),
    }

    Graph { inputs, filter: fl.join(";"), vout, aout: "[aout]".into(), duration: total }
}
