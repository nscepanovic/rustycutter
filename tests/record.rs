//! Real recording: 3 s of screen + camera + mic, on the main thread like the app.
//! Opt in, it needs screen and camera permissions:
//!   RUSTYCUTTER_RECORD_TEST=1 cargo test --test record
//!   RUSTYCUTTER_CAMERA="OsmoPocket3" picks a camera by name, RUSTYCUTTER_MIC a mic.

use rustycutter::media;
use rustycutter::recorder::*;
use std::time::Duration;

fn main() {
    if std::env::var("RUSTYCUTTER_RECORD_TEST").is_err() {
        println!("record test skipped (set RUSTYCUTTER_RECORD_TEST=1)");
        return;
    }
    let d = list_devices().expect("devices");
    let camera = std::env::var("RUSTYCUTTER_CAMERA")
        .ok()
        .and_then(|n| d.cameras.iter().find(|c| c.0 == n).cloned())
        .or_else(|| d.cameras.first().cloned());
    println!("camera {:?}", camera.as_ref().map(|c| &c.0));
    let opts = Options {
        source: Source::Display(d.displays[0].id),
        camera,
        mic: std::env::var("RUSTYCUTTER_MIC")
            .ok()
            .and_then(|n| d.mics.iter().find(|m| m.1 == n).cloned())
            .or_else(|| d.default_mic.and_then(|i| d.mics.get(i).cloned())),
        system_audio: true,
        cursor: true,
    };
    println!("mic {:?}", opts.mic.as_ref().map(|m| &m.1));
    let with_mic = opts.mic.is_some() && opts.camera.is_some();
    let mut r = Recording::start(&opts, &std::env::temp_dir().join("rustycutter-record-test"), None).expect("start");
    std::thread::sleep(Duration::from_secs(3));
    r.request_stop();
    while !r.is_finished() {
        std::thread::sleep(Duration::from_millis(50));
    }
    let (out, cam) = r.finish();
    drop(cam);
    println!("camera stopped {:.3}s after screen", out.camera_stop_after_screen);
    let mut durs = vec![];
    if with_mic {
        let cam = media::probe(out.camera.as_ref().unwrap(), 1).expect("probe");
        assert!(cam.has_audio, "the mic should be in the camera file");
    }
    for f in [out.screen, out.camera].into_iter().flatten() {
        let m = media::probe(&f, 1).expect("probe");
        println!("{} {}x{} {:.2}s audio={} crop={:?}", f.display(), m.width, m.height, m.duration, m.has_audio, media::detect_crop(&m));
        assert!(m.duration > 2.0, "too short");
        durs.push(m.duration);
        std::fs::remove_file(&f).unwrap();
    }
    if durs.len() == 2 {
        println!("camera lead {:.3}s", (durs[1] - durs[0]) - out.camera_stop_after_screen);
    }
    println!("record test ok");
}
