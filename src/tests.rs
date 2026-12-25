//! End-to-end checks against the real ffmpeg. Run with `cargo test`.

use crate::graph;
use crate::media;
use crate::model::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ff(args: &[&str]) {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status().unwrap();
    assert!(ok.success(), "ffmpeg {args:?}");
}

fn fixtures() -> PathBuf {
    let dir = std::env::temp_dir().join("rustycutter-test");
    std::fs::create_dir_all(&dir).unwrap();
    let p = |n: &str| dir.join(n).to_string_lossy().to_string();
    ff(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-f", "lavfi", "-i", "sine=f=440:d=4", "-shortest", &p("a.mp4")]);
    ff(&["-f", "lavfi", "-i", "testsrc=s=360x640:r=30:d=3", &p("b.mp4")]);
    ff(&["-f", "lavfi", "-i", "sine=f=220:d=6", &p("music.mp3")]);
    ff(&["-f", "lavfi", "-i", "color=c=orange:s=400x300", "-frames:v", "1", &p("img.png")]);
    dir
}

fn project(dir: &Path) -> Project {
    let mut p = Project::default();
    for n in ["a.mp4", "b.mp4", "music.mp3", "img.png"] {
        let id = p.new_id();
        p.media.push(media::probe(&dir.join(n), id).unwrap());
    }
    assert_eq!(p.media[0].kind, MediaKind::Video);
    assert!(p.media[0].has_audio);
    assert!(!p.media[1].has_audio);
    assert_eq!(p.media[2].kind, MediaKind::Audio);
    assert_eq!(p.media[3].kind, MediaKind::Image);

    // V1: a (3 s, with its sound linked on A1), b at 2x (1.5 s), an image (2 s).
    let v1 = p.add_track(TrackKind::Video);
    let a1 = p.add_track(TrackKind::Audio);
    let id_of = |i: usize| p.media[i].id;
    let (m_a, m_b, m_music, m_img) = (id_of(0), id_of(1), id_of(2), id_of(3));
    let mut a = Clip::new(p.new_id(), m_a, 0.0, 4.0);
    a.src_in = 1.0;
    a.fade_in = 0.5;
    a.saturation = 0.0;
    a.link = Some(p.new_id());
    let mut a_snd = a.clone();
    a_snd.id = p.new_id();
    let mut b = Clip::new(p.new_id(), m_b, 3.0, 3.0);
    b.speed = 2.0;
    let img = Clip::new(p.new_id(), m_img, 4.5, 2.0);
    p.tracks[v1].clips = vec![a, b, img];
    p.tracks[a1].clips = vec![a_snd];
    // V2: picture in picture. A2: music until 7 s.
    let v2 = p.add_track(TrackKind::Video);
    let mut pip = Clip::new(p.new_id(), m_a, 2.0, 2.0);
    pip.scale = 0.4;
    pip.x = 0.84;
    pip.y = 0.78;
    p.tracks[v2].clips.push(pip);
    let a2 = p.add_track(TrackKind::Audio);
    let mut music = Clip::new(p.new_id(), m_music, 1.0, 6.0);
    music.volume = 0.5;
    music.fade_out = 1.0;
    p.tracks[a2].clips.push(music);
    let id = p.new_id();
    p.texts.push(TextItem { id, text: "Hello\nworld".into(), start: 0.5, duration: 2.0, size: 96.0, color: [255, 255, 0], background: true, x: 0.5, y: 0.8 });
    p
}

#[test]
fn preview_export_roundtrip() {
    let dir = fixtures();
    let p = project(&dir);
    // 3 s + 1.5 s + 2 s of video, audio until 7 s.
    assert!((p.tracks[0].end() - 6.5).abs() < 1e-9);
    assert!((p.duration() - 7.0).abs() < 1e-9);
    assert_eq!(p.track_label(1), "V2");
    assert_eq!(p.track_label(3), "A2");

    // Preview frame mid clip: the portrait clip b fills the frame height.
    let (w, h) = p.aspect.size(360);
    let fr = crate::player::frame_at(&p, 0, 4.0, w, h).unwrap();
    assert_eq!(fr.rgba.len(), (fr.w * fr.h * 4) as usize);
    assert_eq!(fr.h, h);
    assert!(fr.w < w / 2);

    // Audio-only graph renders.
    let g = graph::build(&p, None, &[], None);
    let out = Command::new("ffmpeg")
        .args(["-v", "error"])
        .args(&g.inputs)
        .args(["-filter_complex", &g.filter, "-map", &g.aout, "-ss", "2", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let secs = out.stdout.len() as f64 / (48000.0 * 8.0);
    assert!((secs - 5.0).abs() < 0.1, "audio {secs}s");

    // Full export.
    let file = dir.join("out.mp4");
    let state = crate::export::start(p.clone(), 360, file.clone());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        match &*state.lock().unwrap() {
            crate::export::ExportState::Running(_) => continue,
            crate::export::ExportState::Failed(e) => panic!("{e}"),
            crate::export::ExportState::Done(_) => break,
        }
    }
    let probed = media::probe(&file, 99).unwrap();
    assert_eq!((probed.width, probed.height), (640, 360));
    assert!(probed.has_audio);
    assert!((probed.duration - 7.0).abs() < 0.15, "duration {}", probed.duration);

    // Captions burn in: an opaque green box shows while words are on screen, not after.
    let mut p = p;
    let w = |s: f64, t: &str| Word { start: s, end: s + 0.4, text: t.into(), brk: false };
    p.captions = vec![w(1.0, "Hello"), w(1.5, "there,"), w(2.0, "caption"), w(2.5, "test.")];
    p.caption_style.background = [0, 255, 0, 255];
    p.caption_style.words = 2;
    let pages = crate::captions::pages(&p.captions, 2);
    assert_eq!(pages.len(), 2);
    let (pg, active) = crate::captions::state_at(&pages, &p.captions, &p.caption_style, 1.7).unwrap();
    assert_eq!((pg.first, active), (0, Some(1)));
    let file = dir.join("captions.mp4");
    let state = crate::export::start(p.clone(), 360, file.clone());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        match &*state.lock().unwrap() {
            crate::export::ExportState::Running(_) => continue,
            crate::export::ExportState::Failed(e) => panic!("{e}"),
            crate::export::ExportState::Done(_) => break,
        }
    }
    let green = |t: &str| -> usize {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-ss", t, "-i"])
            .arg(&file)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        out.stdout.chunks_exact(3).filter(|c| c[0] < 60 && c[1] > 200 && c[2] < 60).count()
    };
    let (on, off) = (green("1.7"), green("5.5"));
    assert!(on > off + 2000, "caption box not visible: {on} vs {off}");
}

/// Real speech recognition on a sentence spoken by macOS `say`.
/// Downloads the small Base model once. Run: RUSTYCUTTER_SPEECH_TEST=1 cargo test --release speech
#[test]
fn speech_to_words() {
    if std::env::var_os("RUSTYCUTTER_SPEECH_TEST").is_none() {
        return;
    }
    use crate::transcribe::{self, Job, SpeechModel};
    let dir = fixtures();
    let aiff = dir.join("speech.aiff");
    let ok = Command::new("say").arg("-o").arg(&aiff).arg("Hello world. This is a caption test for the video editor.").status().unwrap();
    assert!(ok.success());
    let wav = dir.join("speech.wav");
    ff(&["-i", &aiff.to_string_lossy(), &wav.to_string_lossy()]);
    let mut p = Project::default();
    let m = media::probe(&wav, 1).unwrap();
    let id = p.new_id();
    p.media.push(m.clone());
    let a1 = p.add_track(TrackKind::Audio);
    p.tracks[a1].clips.push(Clip::new(id, m.id, 2.0, m.duration));

    let wait = |h: transcribe::Handle| -> Vec<Word> {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(200));
            match h.lock().unwrap().clone() {
                Job::Running(..) => continue,
                Job::Failed(e) => panic!("{e}"),
                Job::Done(w) => return w,
            }
        }
    };
    if !SpeechModel::Base.installed() {
        wait(transcribe::download(SpeechModel::Base));
    }
    let words = wait(transcribe::start(p, SpeechModel::Base, "en"));
    for w in &words {
        println!("{:6.2} {:6.2} {}", w.start, w.end, w.text);
    }
    let text = words.iter().map(|w| w.text.to_lowercase()).collect::<Vec<_>>().join(" ");
    assert!(text.contains("caption"), "{text}");
    // The audio starts 2 s into the timeline, so the first word does too.
    assert!(words[0].start > 1.5 && words[0].start < 3.0, "first word at {}", words[0].start);
}

#[test]
fn srt_cues_stay_whole() {
    let src = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,000\r\nHello <i>there</i>\r\n\r\n2\r\n00:00:02,100 --> 00:00:04,100 X1:0\r\nsecond cue,\r\nthree words\r\n";
    let (words, most) = crate::captions::parse_srt(src).unwrap();
    let texts: Vec<_> = words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, ["Hello", "there", "second", "cue,", "three", "words"]);
    assert_eq!(most, 4);
    assert!((words[2].start - 2.1).abs() < 1e-9 && (words[5].end - 4.1).abs() < 1e-9);
    // Even with room for 6 words, the second cue starts its own caption.
    let pages = crate::captions::pages(&words, 6);
    assert_eq!(pages.iter().map(|p| (p.first, p.last)).collect::<Vec<_>>(), [(0, 2), (2, 6)]);
}

#[test]
fn old_projects_move_onto_tracks() {
    let json = r#"{"media":[
        {"id":1,"path":"/x/screen.mp4","kind":"Video","duration":10.0,"width":1920,"height":1080,"has_audio":true},
        {"id":2,"path":"/x/cam.mov","kind":"Video","duration":10.0,"width":1280,"height":720,"has_audio":true},
        {"id":3,"path":"/x/m.mp3","kind":"Audio","duration":30.0,"width":0,"height":0,"has_audio":true}],
      "video":[{"id":4,"media":1,"src_in":0.0,"src_out":4.0,"speed":1.0,"volume":0.8,"fade_in":0.0,"fade_out":0.0,"brightness":0.0,"contrast":1.0,"saturation":1.0},
               {"id":5,"media":1,"src_in":6.0,"src_out":8.0,"speed":1.0,"volume":1.0,"fade_in":0.0,"fade_out":0.0,"brightness":0.0,"contrast":1.0,"saturation":1.0}],
      "audio":[{"id":6,"media":3,"start":1.0,"src_in":0.0,"src_out":5.0,"volume":0.3,"fade_in":0.0,"fade_out":0.0}],
      "overlays":[{"id":7,"media":2,"start":0.0,"src_in":0.0,"src_out":6.0,"volume":1.0,"x":0.8,"y":0.8,"scale":0.25}],
      "texts":[],"aspect":"Wide","next_id":8}"#;
    let mut p: Project = serde_json::from_str(json).unwrap();
    p.migrate();
    let kinds: Vec<_> = p.tracks.iter().map(|t| (t.kind, t.clips.len())).collect();
    assert_eq!(kinds, [(TrackKind::Video, 2), (TrackKind::Video, 1), (TrackKind::Audio, 2), (TrackKind::Audio, 1), (TrackKind::Audio, 1)]);
    // A new project starts with no tracks; nothing to migrate either.
    let mut empty = Project::default();
    empty.migrate();
    assert!(empty.tracks.is_empty());
    // The second main clip starts where the first ends, and its sound is linked.
    let v1 = &p.tracks[0].clips;
    assert!((v1[1].start - 4.0).abs() < 1e-9);
    assert_eq!(p.linked(v1[1].id).len(), 2);
    assert!((p.clip(p.linked(4)[1]).unwrap().volume - 0.8).abs() < 1e-6);
    // Same picture size: 25% of the frame width, and a 16:9 camera fills a 16:9 frame at 1.
    assert!((p.tracks[1].clips[0].scale - 0.25).abs() < 1e-6);
    // Saved again, it has tracks only.
    let s = serde_json::to_string(&p).unwrap();
    assert!(!s.contains("\"overlays\"") && s.contains("\"tracks\""));
}

#[test]
fn tracks_reorder_within_their_kind() {
    let mut p = Project::default();
    let v1 = p.add_track(TrackKind::Video);
    p.add_track(TrackKind::Audio);
    let v2 = p.add_track(TrackKind::Video);
    let ids: Vec<u64> = p.tracks.iter().map(|t| t.id).collect();
    // A new video track goes above the others of its kind, before the audio tracks.
    assert_eq!((v1, v2, p.tracks[2].kind), (0, 1, TrackKind::Audio));
    // On screen V2 is above V1: "up" from V1 is V2, nothing is above V2.
    assert_eq!(p.track_neighbor(0, true), Some(1));
    assert_eq!(p.track_neighbor(1, true), None);
    assert_eq!(p.track_neighbor(2, true), None);
    p.move_track(0, 1);
    assert_eq!(p.tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [ids[1], ids[0], ids[2]]);
    assert_eq!(p.track_label(0), "V1");
}
