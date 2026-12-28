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

// ---------- editing, no ffmpeg needed ----------

fn item(id: u64, kind: MediaKind, duration: f64, has_audio: bool) -> MediaItem {
    MediaItem { id, path: PathBuf::from(format!("/m/{id}")), kind, duration, width: 1920, height: 1080, has_audio, crop: None }
}

/// A 10 s video with sound on V1 (sound linked on A1) and 20 s of music on A2.
fn editing_project() -> (Project, u64, u64) {
    let mut p = Project::default();
    p.aspect = Aspect::Vertical;
    let (v, music) = (p.new_id(), p.new_id());
    p.media.push(item(v, MediaKind::Video, 10.0, true));
    p.media.push(item(music, MediaKind::Audio, 20.0, false));
    let clip = p.place_media(v, 0.0, None).unwrap();
    let m = p.place_media(music, 0.0, None).unwrap();
    (p, clip, m)
}

fn kinds(p: &Project) -> Vec<(TrackKind, usize)> {
    p.tracks.iter().map(|t| (t.kind, t.clips.len())).collect()
}

#[test]
fn placing_a_video_links_its_sound() {
    let (p, clip, music) = editing_project();
    // The first video sets the format.
    assert_eq!(p.aspect, Aspect::Wide);
    assert_eq!(kinds(&p), [(TrackKind::Video, 1), (TrackKind::Audio, 1), (TrackKind::Audio, 1)]);
    let linked = p.linked(clip);
    assert_eq!(linked.len(), 2);
    let snd = p.clip(linked[1]).unwrap();
    assert_eq!((p.track_of(snd.id), snd.start, snd.src_out), (Some(1), 0.0, 10.0));
    // Music has no link and gets its own track.
    assert_eq!((p.linked(music), p.track_of(music)), (vec![music], Some(2)));
}

#[test]
fn split_cuts_picture_and_sound_together() {
    let (mut p, clip, music) = editing_project();
    p.clip_mut(clip).unwrap().speed = 2.0; // 5 s on the timeline
    let snd = p.linked(clip)[1];
    p.clip_mut(snd).unwrap().speed = 2.0;
    p.split_linked(clip, 2.0);
    assert_eq!(kinds(&p), [(TrackKind::Video, 2), (TrackKind::Audio, 2), (TrackKind::Audio, 1)]);
    let (left, right) = (&p.tracks[0].clips[0], &p.tracks[0].clips[1]);
    // At 2x, 2 s on the timeline is 4 s into the source.
    assert_eq!((left.src_out, right.src_in, right.start), (4.0, 4.0, 2.0));
    // The right halves are linked to each other, not to the left ones.
    let r = p.linked(right.id);
    assert_eq!(r.len(), 2);
    assert!(!r.contains(&clip) && !r.contains(&snd));
    assert_eq!(p.linked(clip), [clip, snd]);
    // The music was not selected, so it is not cut.
    assert_eq!(p.linked(music), [music]);
    // No cut right at an edge.
    p.split_linked(clip, 0.01);
    assert_eq!(p.tracks[0].clips.len(), 2);
}

#[test]
fn locked_tracks_are_not_cut_or_deleted() {
    let (mut p, clip, _) = editing_project();
    p.tracks[1].locked = true;
    p.split_linked(clip, 3.0);
    p.split_all(6.0);
    // V1 cut twice, A1 (locked) not at all, A2 music cut once.
    assert_eq!(kinds(&p), [(TrackKind::Video, 3), (TrackKind::Audio, 1), (TrackKind::Audio, 2)]);
    p.delete_clip(clip);
    assert_eq!(kinds(&p), [(TrackKind::Video, 2), (TrackKind::Audio, 1), (TrackKind::Audio, 2)]);
    assert!(p.clip_locked(p.tracks[1].clips[0].id));
}

#[test]
fn split_all_cuts_every_track_text_and_caption() {
    let (mut p, clip, music) = editing_project();
    let id = p.new_id();
    p.texts.push(TextItem { id, text: "Hi".into(), start: 1.0, duration: 8.0, size: 96.0, color: [255; 3], background: false, x: 0.5, y: 0.5 });
    let w = |s: f64, t: &str| Word { start: s, end: s + 0.4, text: t.into(), brk: false };
    p.captions = vec![w(3.0, "one"), w(3.5, "two"), w(4.0, "three"), w(4.5, "four")];
    p.split_all(4.0);
    assert_eq!(kinds(&p), [(TrackKind::Video, 2), (TrackKind::Audio, 2), (TrackKind::Audio, 2)]);
    assert_eq!(p.texts.iter().map(|t| (t.start, t.duration)).collect::<Vec<_>>(), [(1.0, 3.0), (4.0, 5.0)]);
    // A new caption starts at "three", so "two" and "three" are never on screen together.
    assert_eq!(p.captions.iter().map(|w| w.brk).collect::<Vec<_>>(), [false, false, true, false]);
    assert_eq!(crate::captions::pages(&p.captions, 10).len(), 2);
    // Right halves of the video and its sound are linked; the music stays alone.
    let right = p.tracks[0].clips[1].id;
    assert_eq!(p.linked(right).len(), 2);
    assert_eq!(p.linked(p.tracks[2].clips[1].id).len(), 1);
    // Deleting the left video takes its sound along, and leaves the rest.
    p.delete_clip(clip);
    assert_eq!(kinds(&p), [(TrackKind::Video, 1), (TrackKind::Audio, 1), (TrackKind::Audio, 2)]);
    assert!(p.clip(music).is_some());
}

#[test]
fn caption_edits_keep_captions_whole() {
    use crate::captions::{insert_text, page_text, pages, retime_page, set_page_text};
    let mut words = vec![];
    insert_text(&mut words, 1.0, 2.0, "first caption");
    insert_text(&mut words, 5.0, 6.0, "third");
    let at = insert_text(&mut words, 3.0, 4.0, "second one here");
    assert_eq!(at, 2);
    let pg = pages(&words, 10);
    assert_eq!(pg.iter().map(|p| page_text(&words, *p)).collect::<Vec<_>>(), ["first caption", "second one here", "third"]);
    // Same word count keeps times; another count spreads words over the caption.
    set_page_text(&mut words, pg[1], "the second caption");
    assert_eq!((words[2].start, words[4].end), (3.0, 4.0));
    let pg = pages(&words, 10);
    set_page_text(&mut words, pg[1], "two");
    assert_eq!((words.len(), words[2].start, words[2].end, words[2].brk), (4, 3.0, 4.0, true));
    let pg = pages(&words, 10);
    retime_page(&mut words, pg[0], 0.0, 4.0);
    assert_eq!((words[0].start, words[1].end), (0.0, 4.0));
}

#[test]
fn projects_save_load_and_move_from_the_old_name() {
    let home = std::env::temp_dir().join(format!("rustycutter-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let old = home.join("Movies/Cutframe/Trip");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(home.join("Library/Application Support/Cutframe/models")).unwrap();
    let (p, clip, _) = editing_project();
    crate::projects::save(&old, &p).unwrap();
    std::fs::rename(old.join(crate::projects::FILE), old.join("project.cutframe")).unwrap();

    crate::projects::move_old_data_in(&home);
    let dir = home.join("Movies/Rusty Cutter/Trip");
    assert!(dir.join(crate::projects::FILE).exists() && !home.join("Movies/Cutframe").exists());
    assert!(home.join("Library/Application Support/Rusty Cutter/models").is_dir());
    let back = crate::projects::load(&dir).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), serde_json::to_string(&p).unwrap());
    assert_eq!(back.linked(clip).len(), 2);
    let _ = std::fs::remove_dir_all(&home);
}

// ---------- transitions ----------

fn wipe(d: f64, align: Align) -> Option<Transition> {
    Some(Transition { kind: "wipeleft".into(), duration: d, align })
}

#[test]
fn transitions_stay_on_the_left_half_and_old_projects_load() {
    let (mut p, v, _) = editing_project();
    let ti = p.track_of(v).unwrap();
    p.tracks[ti].clips[0].transition = wipe(1.0, Align::Center);
    let right = p.split_clip(v, 2.0, None).unwrap();
    assert_eq!(p.clip(v).unwrap().transition, wipe(1.0, Align::Center));
    assert_eq!(p.clip(right).unwrap().transition, None);
    // The right half starts where the left ends.
    let t = &p.tracks[ti];
    let (left, r) = (p.clip(v).unwrap(), p.clip(right).unwrap());
    assert_eq!(t.clip_before(r).map(|c| c.id), Some(v));
    assert_eq!(t.clip_after(left).map(|c| c.id), Some(right));
    assert!(t.clip_before(left).is_none());
    // With nothing before, it all plays after the start whatever the alignment.
    assert_eq!(t.transition_span(left), (0.0, 1.0));

    // Around a cut at 2 s: where it sits, and each side kept inside its clip.
    let mut t = Track::new(1, TrackKind::Video);
    t.clips = vec![Clip::new(2, 1, 0.0, 2.0), Clip::new(3, 1, 2.0, 0.4)];
    for (align, span, solo_a, solo_b) in [
        (Align::Center, (0.5, 0.4), (0.0, 1.5), (0.4, 0.4)),
        (Align::End, (1.0, 0.0), (0.0, 1.0), (0.0, 0.4)),
        (Align::Start, (0.0, 0.4), (0.0, 2.0), (0.4, 0.4)),
    ] {
        t.clips[1].transition = wipe(1.0, align);
        assert_eq!(t.transition_span(&t.clips[1]), span, "{align:?}");
        assert_eq!(t.solo_part(&t.clips[0]), solo_a, "{align:?}");
        assert_eq!(t.solo_part(&t.clips[1]), solo_b, "{align:?}");
    }
    t.clips[1].transition = wipe(1.0, Align::Center);
    assert_eq!(t.transition_at(1.6).map(|c| c.id), Some(3));
    assert!(t.transition_at(1.4).is_none());
    // Saved without a transition field, loads as none; saved with none, writes no field.
    let json = serde_json::to_string(&Clip::new(1, 1, 0.0, 1.0)).unwrap();
    assert!(!json.contains("transition"));
    let back: Clip = serde_json::from_str(&json).unwrap();
    assert_eq!(back.transition, None);
    for (kind, _, group) in TRANSITIONS {
        assert!(["Dissolve", "Iris", "Motion", "Wipe"].contains(group), "{kind}");
    }
}

/// Red then blue, blue wiping in over 1 s. The red media ends at the cut, so its last frame is held.
#[test]
fn transition_shows_both_clips_in_preview_and_export() {
    let dir = std::env::temp_dir().join("rustycutter-test-transition");
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    for (n, color) in [("red.mp4", "red"), ("blue.mp4", "blue")] {
        let f = dir.join(n);
        ff(&["-f", "lavfi", "-i", &format!("color=c={color}:s=320x180:r=30:d=2"), &f.to_string_lossy()]);
        let id = p.new_id();
        p.media.push(media::probe(&f, id).unwrap());
    }
    let (red, blue) = (p.media[0].id, p.media[1].id);
    let v1 = p.add_track(TrackKind::Video);
    let a = Clip::new(p.new_id(), red, 0.0, 2.0);
    let mut b = Clip::new(p.new_id(), blue, 2.0, 2.0);
    b.transition = wipe(1.0, Align::Start);
    p.tracks[v1].clips = vec![a, b];
    assert!((p.duration() - 4.0).abs() < 1e-9, "a transition keeps the timeline length");

    // (red, blue) pixel counts in an RGBA or RGB frame.
    let count = |px: &[u8], n: usize| {
        let red = px.chunks_exact(n).filter(|c| c[0] > 200 && c[2] < 60).count();
        let blue = px.chunks_exact(n).filter(|c| c[2] > 200 && c[0] < 60).count();
        (red, blue)
    };
    let (w, h) = p.aspect.size(180);
    let at = |t: f64| {
        let fr = crate::player::frame_at(&p, 0, t, w, h).unwrap();
        assert_eq!(fr.rgba.len(), (fr.w * fr.h * 4) as usize);
        count(&fr.rgba, 4)
    };
    let (r, b) = at(2.5);
    assert!(r > 1000 && b > 1000, "preview mid transition: red {r} blue {b}");
    assert_eq!(at(3.5).0, 0, "preview after the transition is all blue");
    // Every offered transition renders.
    for (kind, ..) in TRANSITIONS {
        let mut q = p.clone();
        q.tracks[v1].clips[1].transition = Some(Transition { kind: kind.to_string(), duration: 1.0, align: Align::Start });
        assert!(crate::player::frame_at(&q, 0, 2.5, w, h).is_some(), "{kind} does not render");
    }

    let file = dir.join("out.mp4");
    let state = crate::export::start(p.clone(), 180, file.clone());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        match &*state.lock().unwrap() {
            crate::export::ExportState::Running(_) => continue,
            crate::export::ExportState::Failed(e) => panic!("{e}"),
            crate::export::ExportState::Done(_) => break,
        }
    }
    assert!((media::probe(&file, 9).unwrap().duration - 4.0).abs() < 0.15);
    let frame = |t: &str| {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-ss", t, "-i"])
            .arg(&file)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        count(&out.stdout, 3)
    };
    let (r, b) = frame("2.5");
    assert!(r > 1000 && b > 1000, "export mid transition: red {r} blue {b}");
    let (r, b) = frame("1.5");
    assert!(r > 1000 && b == 0, "before the cut: red {r} blue {b}");
    let (r, b) = frame("3.5");
    assert!(r == 0 && b > 1000, "after the transition: red {r} blue {b}");

    // Centered on the cut: half over the end of red (its last frame held), half over blue.
    let mut q = p.clone();
    q.tracks[v1].clips[1].transition = wipe(1.0, Align::Center);
    let at = |t: f64| {
        let fr = crate::player::frame_at(&q, 0, t, w, h).unwrap();
        count(&fr.rgba, 4)
    };
    let (r, b) = at(2.0);
    assert!(r > 1000 && b > 1000, "centered, at the cut: red {r} blue {b}");
    assert_eq!(at(1.4).1, 0, "centered, before it starts: all red");
    assert_eq!(at(2.6).0, 0, "centered, after it ends: all blue");
    let file = dir.join("centered.mp4");
    let state = crate::export::start(q.clone(), 180, file.clone());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        match &*state.lock().unwrap() {
            crate::export::ExportState::Running(_) => continue,
            crate::export::ExportState::Failed(e) => panic!("{e}"),
            crate::export::ExportState::Done(_) => break,
        }
    }
    assert!((media::probe(&file, 9).unwrap().duration - 4.0).abs() < 0.15);
    let frame = |t: &str| {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-ss", t, "-i"])
            .arg(&file)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        count(&out.stdout, 3)
    };
    let (r, b) = frame("2.0");
    assert!(r > 1000 && b > 1000, "centered export at the cut: red {r} blue {b}");
    assert_eq!(frame("1.3").1, 0, "centered export before it: all red");
    assert_eq!(frame("2.7").0, 0, "centered export after it: all blue");

    // Into the first clip, with nothing before it: it comes in over black.
    p.tracks[v1].clips[0].transition = Some(Transition { kind: "fade".into(), duration: 1.0, align: Align::Center });
    let fr = crate::player::frame_at(&p, 0, 0.5, w, h).unwrap();
    let half = fr.rgba.chunks_exact(4).filter(|c| c[3] > 60 && c[3] < 200).count();
    assert!(half > 1000, "first clip fades in from transparent");
}

#[test]
fn files_go_on_the_timeline_in_order_with_music_under_them() {
    let mut p = Project::default();
    let ids: Vec<u64> = [(MediaKind::Video, 4.0, true), (MediaKind::Image, 2.0, false), (MediaKind::Audio, 3.0, false), (MediaKind::Video, 5.0, false), (MediaKind::Audio, 2.0, false)]
        .into_iter()
        .map(|(k, d, a)| {
            let id = p.new_id();
            p.media.push(item(id, k, d, a));
            id
        })
        .collect();
    let clips = p.append_media(&ids);
    assert_eq!(clips.len(), 5);
    let start = |i: usize| p.clip(clips[i]).unwrap().start;
    // Video, picture, video one after another on V1.
    assert_eq!((start(0), start(1), start(3)), (0.0, 4.0, 6.0));
    let v1 = p.track_of(clips[0]).unwrap();
    assert_eq!(p.track_of(clips[1]), Some(v1));
    assert_eq!(p.track_of(clips[3]), Some(v1));
    // The first video's sound is linked under it; music starts at 0 on its own track, one after another.
    let sound = p.linked(clips[0]).into_iter().find(|&c| c != clips[0]).unwrap();
    assert_eq!((start(2), start(4)), (0.0, 3.0));
    let music = p.track_of(clips[2]).unwrap();
    assert_eq!(p.tracks[music].kind, TrackKind::Audio);
    assert_ne!(Some(music), p.track_of(sound));
    assert_eq!(p.track_of(clips[4]), Some(music));
}

#[test]
fn overlay_blends_with_the_track_below_around_its_start_and_end() {
    // Model: a clip at 2..4 on its own track, nothing touching it.
    let mut t = Track::new(1, TrackKind::Video);
    t.clips = vec![Clip::new(2, 1, 2.0, 2.0)];
    t.clips[0].transition = wipe(1.0, Align::Center);
    t.clips[0].out = wipe(1.0, Align::Center);
    let c = &t.clips[0];
    assert_eq!(t.transition_span(c), (0.5, 0.5), "in: half before its start");
    assert_eq!(t.out_span(c), (0.5, 0.5), "out: half after its end");
    assert_eq!(t.solo_part(c), (0.5, 1.5));
    assert_eq!(t.transition_at(1.6).map(|c| c.id), Some(2));
    assert_eq!(t.out_at(4.4).map(|c| c.id), Some(2));
    assert!(t.transition_at(1.4).is_none() && t.out_at(4.6).is_none());
    for (align, span) in [(Align::End, (1.0, 0.0)), (Align::Start, (0.0, 1.0))] {
        t.clips[0].out = wipe(1.0, align);
        assert_eq!(t.out_span(&t.clips[0]), span, "{align:?}");
    }
    // A clip 0.3 s behind it takes the room it needs first.
    t.clips[0].out = wipe(1.0, Align::Start);
    let mut n = Clip::new(3, 1, 4.3, 1.0);
    n.transition = wipe(0.4, Align::Center);
    t.clips.push(n);
    assert_eq!(t.transition_span(&t.clips[1]), (0.2, 0.2));
    assert!((t.out_span(&t.clips[0]).1 - 0.1).abs() < 1e-9);
    // A clip right after it: the way out is the next clip's transition.
    t.clips[1].start = 4.0;
    assert_eq!(t.out_span(&t.clips[0]), (0.0, 0.0));
    // Before the start of the timeline there is no room.
    let mut first = Track::new(1, TrackKind::Video);
    first.clips = vec![Clip::new(2, 1, 0.0, 2.0)];
    first.clips[0].transition = wipe(1.0, Align::Center);
    assert_eq!(first.transition_span(&first.clips[0]), (0.0, 1.0), "all of it after the start");

    // Preview and export: blue over red, fading in around 2 s and out around 4 s.
    let dir = std::env::temp_dir().join("rustycutter-test-overlay");
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    for (n, color, d) in [("red.mp4", "red", 6), ("blue.mp4", "blue", 2)] {
        let f = dir.join(n);
        ff(&["-f", "lavfi", "-i", &format!("color=c={color}:s=320x180:r=30:d={d}"), &f.to_string_lossy()]);
        let id = p.new_id();
        p.media.push(media::probe(&f, id).unwrap());
    }
    let (red, blue) = (p.media[0].id, p.media[1].id);
    let v1 = p.add_track(TrackKind::Video);
    let v2 = p.add_track(TrackKind::Video);
    p.tracks[v1].clips = vec![Clip::new(p.new_id(), red, 0.0, 6.0)];
    let mut b = Clip::new(p.new_id(), blue, 2.0, 2.0);
    b.transition = Some(Transition { kind: "fade".into(), duration: 1.0, align: Align::Center });
    b.out = Some(Transition { kind: "fade".into(), duration: 1.0, align: Align::Center });
    p.tracks[v2].clips = vec![b];
    let (w, h) = p.aspect.size(180);
    let alpha = |t: f64| {
        crate::player::frame_at(&p, v2, t, w, h).map(|fr| {
            let n = fr.rgba.len() / 4;
            fr.rgba.chunks_exact(4).map(|c| c[3] as usize).sum::<usize>() / n
        })
    };
    assert_eq!(alpha(1.4), None, "nothing on top before the transition");
    let a = alpha(2.0).unwrap();
    assert!((90..170).contains(&a), "half way in at the clip start: alpha {a}");
    assert!(alpha(1.7).unwrap() > 0, "it starts before the clip");
    assert!(alpha(3.0).unwrap() > 250, "fully on top in the middle");
    let a = alpha(4.0).unwrap();
    assert!((90..170).contains(&a), "half way out at the clip end: alpha {a}");
    assert!(alpha(4.3).unwrap() > 0, "it ends after the clip");
    assert_eq!(alpha(4.6), None, "gone after the way out");

    let file = dir.join("out.mp4");
    let state = crate::export::start(p.clone(), 180, file.clone());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        match &*state.lock().unwrap() {
            crate::export::ExportState::Running(_) => continue,
            crate::export::ExportState::Failed(e) => panic!("{e}"),
            crate::export::ExportState::Done(_) => break,
        }
    }
    let frame = |t: &str| {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-ss", t, "-i"])
            .arg(&file)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        let px = out.stdout;
        let red = px.chunks_exact(3).filter(|c| c[0] > 200 && c[2] < 60).count();
        let blue = px.chunks_exact(3).filter(|c| c[2] > 200 && c[0] < 60).count();
        let mix = px.chunks_exact(3).filter(|c| (70..190).contains(&c[0]) && (30..190).contains(&c[2])).count();
        (red, blue, mix)
    };
    let all = (w * h) as usize;
    assert!(frame("1.3").0 > all / 2, "red only before");
    assert!(frame("2.0").2 > all / 2, "blend at the clip start: {:?}", frame("2.0"));
    assert!(frame("3.0").1 > all / 2, "blue in the middle");
    assert!(frame("4.0").2 > all / 2, "blend at the clip end: {:?}", frame("4.0"));
    assert!(frame("4.7").0 > all / 2, "red only after");
}

#[test]
fn copied_clips_paste_at_the_playhead_with_their_sound() {
    let (mut p, clip, _) = editing_project();
    let ti = p.track_of(clip).unwrap();
    p.tracks[ti].clips[0].volume = 0.5;
    let copy = p.copy_clip(clip);
    assert_eq!(copy.len(), 2, "the picture and its sound");

    // Room on the same tracks: they go there, linked to each other only.
    let ids = p.paste_clips(&copy, 12.0);
    assert_eq!(ids.len(), 2);
    assert_eq!(kinds(&p), [(TrackKind::Video, 2), (TrackKind::Audio, 2), (TrackKind::Audio, 1)]);
    let v = p.clip(ids[0]).unwrap();
    assert_eq!((v.start, v.volume, p.track_of(v.id)), (12.0, 0.5, Some(ti)));
    let mut l = p.linked(ids[0]);
    l.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(l, want, "the copies are linked together, not to the original");
    assert_eq!(p.linked(clip).len(), 2);
    assert!(p.clip(ids[1]).is_some_and(|s| s.start == 12.0));

    // No room: new tracks, nothing moved or covered.
    let ids = p.paste_clips(&copy, 5.0);
    assert_eq!(kinds(&p), [(TrackKind::Video, 2), (TrackKind::Video, 1), (TrackKind::Audio, 2), (TrackKind::Audio, 1), (TrackKind::Audio, 1)]);
    assert!(ids.iter().all(|&id| p.clip(id).is_some_and(|c| c.start == 5.0)));

    // A locked track is skipped.
    let mut q = p.clone();
    q.tracks[ti].locked = true;
    let ids = q.paste_clips(&copy, 30.0);
    assert_ne!(q.track_of(ids[0]), Some(ti));

    // A text pastes at the playhead with its look; not onto a locked Text track.
    let t = TextItem { id: 99, text: "Hi".into(), start: 1.0, duration: 2.0, size: 80.0, color: [255, 0, 0], background: true, x: 0.3, y: 0.4 };
    let id = p.paste_text(&t, 7.0).unwrap();
    let c = p.texts.iter().find(|c| c.id == id).unwrap();
    assert_eq!((c.start, c.duration, c.text.as_str(), c.color, c.x), (7.0, 2.0, "Hi", [255, 0, 0], 0.3));
    assert!(p.text_track);
    p.texts_locked = true;
    assert_eq!(p.paste_text(&t, 9.0), None);

    // Its media is gone: nothing to paste.
    p.remove_media(copy[0].1.media);
    assert!(p.paste_clips(&copy, 40.0).is_empty());
}

#[test]
fn all_captions_move_together_and_not_before_zero() {
    let w = |s: f64, e: f64, t: &str, brk: bool| Word { start: s, end: e, text: t.into(), brk };
    let words = vec![w(1.0, 1.5, "I", true), w(1.5, 2.0, "za", false), w(5.0, 6.0, "mene", true)];
    let moved = crate::captions::shift_all(&words, 0.4);
    let times: Vec<(f64, f64)> = moved.iter().map(|w| (w.start, w.end)).collect();
    assert_eq!(times, [(1.4, 1.9), (1.9, 2.4), (5.4, 6.4)]);
    assert_eq!(moved.iter().map(|w| (w.text.as_str(), w.brk)).collect::<Vec<_>>(), [("I", true), ("za", false), ("mene", true)]);
    let back = crate::captions::shift_all(&words, -3.0);
    assert_eq!((back[0].start, back[2].start), (0.0, 4.0), "stops at the start of the timeline");
    assert!(crate::captions::shift_all(&[], 1.0).is_empty());
}

#[test]
fn clips_play_from_a_tenth_to_sixteen_times_speed_with_sound() {
    let dir = std::env::temp_dir().join("rustycutter-test-speed");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("v.mp4");
    ff(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=8", "-f", "lavfi", "-i", "sine=f=440:d=8", "-shortest", &f.to_string_lossy()]);
    for (speed, src, want) in [(16.0, 8.0, 0.5), (0.1, 0.3, 3.0)] {
        let mut p = Project::default();
        let id = p.new_id();
        p.media.push(media::probe(&f, id).unwrap());
        let clip = p.place_media(id, 0.0, None).unwrap();
        for c in p.linked(clip) {
            let x = p.clip_mut(c).unwrap();
            x.src_out = src;
            x.speed = speed;
        }
        assert!((p.duration() - want).abs() < 1e-9, "{speed}x: {}", p.duration());
        let file = dir.join(format!("out-{speed}.mp4"));
        let state = crate::export::start(p.clone(), 180, file.clone());
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match &*state.lock().unwrap() {
                crate::export::ExportState::Running(_) => continue,
                crate::export::ExportState::Failed(e) => panic!("{speed}x: {e}"),
                crate::export::ExportState::Done(_) => break,
            }
        }
        let m = media::probe(&file, 9).unwrap();
        assert!(m.has_audio, "{speed}x keeps its sound");
        assert!((m.duration - want).abs() < 0.15, "{speed}x export is {} s, want {want}", m.duration);
    }
}

/// Starts of the clips on track `ti`, in order.
fn starts(p: &Project, ti: usize) -> Vec<f64> {
    let mut s: Vec<f64> = p.tracks[ti].clips.iter().map(|c| c.start).collect();
    s.sort_by(f64::total_cmp);
    s
}

#[test]
fn clips_on_one_track_make_room_instead_of_covering_each_other() {
    // A 10 s video with sound, cut into 0-4, 4-7, 7-10.
    let (mut p, a, _) = editing_project();
    let (v1, a1) = (p.track_of(a).unwrap(), p.track_of(p.linked(a)[1]).unwrap());
    p.split_linked(a, 4.0);
    let b = p.tracks[v1].clips.iter().find(|c| (c.start - 4.0).abs() < 1e-9).unwrap().id;
    p.split_linked(b, 7.0);
    let c = p.tracks[v1].clips.iter().find(|c| (c.start - 7.0).abs() < 1e-9).unwrap().id;
    let moved = |p: &mut Project, id: u64, to: f64| {
        let d = to - p.clip(id).unwrap().start;
        let ids = p.linked(id);
        for &i in &ids {
            p.clip_mut(i).unwrap().start += d;
        }
        p.fit_clips(&ids);
    };
    // The last part dropped into the first half of the first: it goes first.
    moved(&mut p, c, 1.0);
    assert_eq!(starts(&p, v1), vec![0.0, 3.0, 7.0]);
    assert_eq!(p.clip(c).unwrap().start, 0.0);
    assert_eq!(starts(&p, a1), starts(&p, v1), "the sound moves with its picture");
    // Into the second half of a clip: right after it.
    moved(&mut p, c, 5.5);
    assert_eq!(p.clip(c).unwrap().start, 7.0);
    // Dropped where nothing is, it stays there and covers nothing.
    moved(&mut p, c, 20.0);
    assert_eq!(p.clip(c).unwrap().start, 20.0);
    let t = &p.tracks[v1];
    for x in &t.clips {
        assert!(t.free(x.start, x.end(), Some(x.id)), "nothing covers {}", x.start);
    }
    // Two picked clips go to the playhead together, keeping their spacing.
    p.move_clips_to(&[b, c], 0.0);
    assert_eq!(p.clip(b).unwrap().start, 0.0);
    assert_eq!(p.clip(c).unwrap().start, 10.0);
    let t = &p.tracks[v1];
    for x in &t.clips {
        assert!(t.free(x.start, x.end(), Some(x.id)), "after moving both, nothing covers {}", x.start);
    }
    // A longer clip pushes the ones behind it.
    let first = p.tracks[v1].clips.iter().find(|x| x.start == 0.0).unwrap().id;
    let end = p.clip(first).unwrap().end();
    p.clip_mut(first).unwrap().speed = 0.5;
    p.push_behind(first, 0);
    let t = &p.tracks[v1];
    assert!(t.clips.iter().filter(|x| x.id != first).all(|x| x.start >= end * 2.0 - 1e-9));
}

#[test]
fn gifs_are_pictures_that_play_over_and_over_on_top_of_a_video() {
    let dir = std::env::temp_dir().join("rustycutter-test-gif");
    std::fs::create_dir_all(&dir).unwrap();
    let (bg, anim, still) = (dir.join("bg.mp4"), dir.join("anim.gif"), dir.join("still.gif"));
    ff(&["-f", "lavfi", "-i", "color=c=blue:s=320x180:r=30:d=3", &bg.to_string_lossy()]);
    // Half a second red, half a second green.
    ff(&[
        "-f", "lavfi", "-i", "color=c=red:s=64x64:r=10:d=0.5", "-f", "lavfi", "-i", "color=c=lime:s=64x64:r=10:d=0.5",
        "-filter_complex", "[0][1]concat=n=2:v=1", &anim.to_string_lossy(),
    ]);
    ff(&["-f", "lavfi", "-i", "color=c=yellow:s=32x32", "-frames:v", "1", &still.to_string_lossy()]);
    let mut p = Project::default();
    for f in [&bg, &anim, &still] {
        let id = p.new_id();
        p.media.push(media::probe(f, id).unwrap());
    }
    assert_eq!(p.media[1].kind, MediaKind::Image, "a GIF is a picture");
    assert_eq!(p.media[2].kind, MediaKind::Image);
    let (bg_id, anim_id, still_id) = (p.media[0].id, p.media[1].id, p.media[2].id);
    p.place_media(bg_id, 0.0, None).unwrap();
    let v2 = p.add_track(TrackKind::Video);
    let g = p.place_media(anim_id, 0.0, Some(v2)).unwrap();
    {
        let c = p.clip_mut(g).unwrap();
        c.src_out = 3.0;
        c.scale = 0.35;
        c.x = 0.82;
        c.y = 0.76;
    }
    let (w, h) = p.aspect.size(180);
    // Center pixel of the GIF in the preview: red, then green, and red again
    // after it started over.
    let color = |t: f64| {
        let fr = crate::player::frame_at(&p, v2, t, w, h).expect("the GIF shows");
        let i = (((fr.h / 2) * fr.w + fr.w / 2) * 4) as usize;
        (fr.rgba[i], fr.rgba[i + 1])
    };
    let red = |c: (u8, u8)| c.0 > 180 && c.1 < 80;
    let green = |c: (u8, u8)| c.1 > 180 && c.0 < 80;
    for (t, want_red) in [(0.2, true), (0.7, false), (1.2, true), (2.7, false)] {
        let c = color(t);
        assert!(if want_red { red(c) } else { green(c) }, "preview at {t}: {c:?}");
    }
    // Export plays it through, over and over, for its 3 s.
    let file = dir.join("out.mp4");
    let state = crate::export::start(p.clone(), 180, file.clone());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        match &*state.lock().unwrap() {
            crate::export::ExportState::Running(_) => continue,
            crate::export::ExportState::Failed(e) => panic!("{e}"),
            crate::export::ExportState::Done(_) => break,
        }
    }
    assert!((media::probe(&file, 9).unwrap().duration - 3.0).abs() < 0.15);
    let (ow, oh) = (w as usize, h as usize);
    let at = |t: f64| {
        let px = media::decode_frame(&["-ss".into(), format!("{t}"), "-i".into(), file.to_string_lossy().to_string()], "format=rgba", w, h).unwrap();
        // Center of the GIF: 82% across, 76% down.
        let i = (((oh as f64 * 0.76) as usize) * ow + (ow as f64 * 0.82) as usize) * 4;
        (px[i], px[i + 1])
    };
    for (t, want_red) in [(0.2, true), (0.7, false), (1.2, true), (2.7, false)] {
        let c = at(t);
        assert!(if want_red { red(c) } else { green(c) }, "export at {t}: {c:?}");
    }
    // A still GIF lasts as long as it is asked to.
    let s = p.place_media(still_id, 0.0, Some(v2)).unwrap();
    p.clip_mut(s).unwrap().src_out = 2.0;
    let fr = crate::player::frame_at(&p, p.track_of(s).unwrap(), 1.5, w, h).expect("still GIF at 1.5 s");
    assert!(!fr.rgba.is_empty());
}

#[test]
fn top_video_hides_the_one_under_it_from_the_first_frame_and_across_cuts() {
    let dir = std::env::temp_dir().join("rustycutter-test-stack");
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    for (n, color) in [("red.mp4", "red"), ("blue.mp4", "blue")] {
        let f = dir.join(n);
        ff(&["-f", "lavfi", "-i", &format!("color=c={color}:s=320x180:r=30:d=4"), &f.to_string_lossy()]);
        let id = p.new_id();
        p.media.push(media::probe(&f, id).unwrap());
    }
    let (red, blue) = (p.media[0].id, p.media[1].id);
    let v1 = p.add_track(TrackKind::Video);
    let v2 = p.add_track(TrackKind::Video);
    p.tracks[v1].clips = vec![Clip::new(p.new_id(), red, 0.0, 4.0)];
    // Blue on top for the whole time, cut in two at 1.5 s.
    let mut b2 = Clip::new(p.new_id(), blue, 1.5, 4.0);
    b2.src_in = 1.5;
    p.tracks[v2].clips = vec![Clip::new(p.new_id(), blue, 0.0, 1.5), b2];
    let (w, h) = p.aspect.size(180);
    for t0 in [0.0, 1.0] {
        let mut pb = crate::player::Playback::start(p.clone(), t0, w, h, None);
        let mut shown = 0;
        while pb.now() < 2.5 {
            for (i, fr) in pb.poll().into_iter().enumerate() {
                let Some(fr) = fr else { continue };
                if i == 1 {
                    assert!(!fr.rgba.is_empty(), "from {t0}: the top track went empty at {:.3}", fr.t);
                    shown += 1;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(shown > 20, "from {t0}: only {shown} top frames");
    }
}

#[test]
fn transitions_are_rendered_ahead_and_played_from_the_file() {
    let dir = std::env::temp_dir().join("rustycutter-test-ahead");
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    for (n, color) in [("blue.mp4", "blue"), ("green.mp4", "lime")] {
        let f = dir.join(n);
        ff(&["-f", "lavfi", "-i", &format!("color=c={color}:s=320x180:r=30:d=3"), &f.to_string_lossy()]);
        let id = p.new_id();
        p.media.push(media::probe(&f, id).unwrap());
    }
    let (blue, green) = (p.media[0].id, p.media[1].id);
    let v1 = p.add_track(TrackKind::Video);
    let mut b = Clip::new(p.new_id(), green, 1.5, 3.0);
    // A length no other test uses, so the file is new.
    b.transition = Some(Transition { kind: "fade".into(), duration: 0.9, align: Align::Center });
    p.tracks[v1].clips = vec![Clip::new(p.new_id(), blue, 0.0, 1.5), b];
    let (w, h) = p.aspect.size(180);
    let pc = graph::transition_piece(&p, &p.tracks[v1], &p.tracks[v1].clips[1], w, h, 0).unwrap();
    let f = crate::player::piece_file(&pc, w, h);
    let _ = std::fs::remove_file(&f);
    crate::player::prepare(&p, w, h);
    let t = std::time::Instant::now();
    while !f.exists() {
        assert!(t.elapsed().as_secs() < 30, "the transition was not rendered");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // Played from the file: halfway it is half blue, half green.
    let mut pb = crate::player::Playback::start(p.clone(), 1.4, w, h, None);
    let mut mid = None;
    while pb.now() < 1.7 {
        for fr in pb.poll().into_iter().flatten() {
            if (fr.t - 1.5).abs() < 0.02 && !fr.rgba.is_empty() {
                let i = (((fr.h / 2) * fr.w + fr.w / 2) * 4) as usize;
                mid = Some((fr.rgba[i + 1], fr.rgba[i + 2]));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (g, b) = mid.expect("a frame at 1.5 s");
    assert!((90..170).contains(&g) && (90..170).contains(&b), "halfway: green {g}, blue {b}");
}
