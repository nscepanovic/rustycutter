# Rusty Cutter

## What it does
Open-source, simple video editor for macOS: record the screen, an app window and the camera, or start from your own files (`Project::append_media` puts them on the timeline), import media, arrange clips on a timeline, trim, split, add text, music, filters and fades, export MP4. Native app, everything local.

## For whom
Mac users who need quick edits (social clips, tutorials, family videos) and want something free, fast and offline instead of iMovie, CapCut or web editors.

## Stack
Rust. egui/eframe for UI, ScreenCaptureKit (screencapturekit crate) for screen/window recording with mic and system audio, AVFoundation (objc2) for the camera, ffmpeg/ffprobe CLI for decode, preview and export, rodio for preview audio, ab_glyph to render text and captions for export (our ffmpeg build has no drawtext), whisper-rs (whisper.cpp, built from source, needs cmake) for speech to captions.

## How to run
```
brew install ffmpeg cmake
cargo run --release
cargo test   # editing rules + end-to-end check against real ffmpeg
RUSTYCUTTER_RECORD_TEST=1 cargo test --test record   # real 3 s screen+camera recording (needs permissions)
RUSTYCUTTER_SPEECH_TEST=1 cargo test --release --lib speech   # real speech recognition (downloads the 150 MB model once)
scripts/bundle.sh aarch64-apple-darwin   # dist/Rusty Cutter.app + zip (also x86_64-apple-darwin)
```

Releases: bump `version` in Cargo.toml, move CHANGELOG `Unreleased` notes under it, push tag `vX.Y.Z`. `.github/workflows/release.yml` builds both zips and attaches them.

## Code map
- `src/model.rs` project data: media, tracks (video tracks stack bottom first, audio tracks mix; lock, hide/mute; clips linked picture+sound), texts, captions, aspect. `migrate()` turns old projects (main track, overlays, audio) into tracks. Clips on one track never cover each other (`fit_clips`, `push_behind`). Editing operations (place, split, split all, delete with links and locks, move, fit) live on `Project`, so they are tested without the UI
- `src/graph.rs` builds ffmpeg filter graphs (shared by preview and export). A clip's transition (`Clip.transition`, ffmpeg xfade) is a full-frame piece around the cut (`Align`: end at, center on, start at); each side runs past the cut on its media or holds its last or first frame. `Track::transition_span` and `solo_part` say which seconds the piece and each clip cover, `transition_piece` builds it for export, playback and scrubbing alike. With no clip after it, `Clip.out` is the way out to transparent around its end (`out_span`, `out_piece`)
- `src/player.rs` preview playback and scrubbing: one decoder per video track, layers composed in the preview
- `src/export.rs` MP4 export with progress
- `src/textimg.rs` text to PNG
- `src/recorder.rs` screen and window recording, starts/stops everything
- `src/camera.rs` camera session via AVFoundation: live preview frames, records camera + mic to .mov
- `src/live.rs` live screen/window preview (ScreenCaptureKit) and mic level meter (cpal)
- `src/captions.rs` caption pages, spoken word, render to RGBA (preview and export), export track as one ffconcat image sequence
- `src/transcribe.rs` speech model download (~/Library/Application Support/Rusty Cutter/models) and whisper: timeline audio to words
- `src/projects.rs` project folders under ~/Movies/Rusty Cutter (project.rustycutter + recordings)
- `src/app/` UI: `mod.rs` state, autosave, project bar; `home.rs` projects; `record.rs` Record tab; `edit.rs` editor; `captions.rs` captions panel and preview; `theme.rs` look and widgets

## Notes
- Open source (MIT). No other product names, logos or assets in the app or repo.
- Keep this project self-contained. No imports from outside this folder.
- ffmpeg gotcha: always `apad=whole_dur=X`, a bare `apad` after `amix` never ends.
- Runs on macOS 15+, builds with the macOS 26 SDK (Xcode 26; CI uses macos-26). (`.cargo/config.toml` sets the deployment target, `build.rs` finds Swift libs for Command Line Tools).
- ffmpeg avfoundation screen capture is broken on macOS 26 (bad timestamps); screen always goes through ScreenCaptureKit.
- ffmpeg avfoundation gets no frames from some cameras (DJI Osmo Pocket 3), so the camera uses AVFoundation directly.
- `AVCaptureSession.stopRunning` waits on the main thread: call it from the main thread (the app does), never from a worker.
- Setting `sessionPreset` to InputPriority by hand throws an ObjC exception (abort). Set the device format after `commitConfiguration` instead.
- `packaging/Info.plist` holds the camera and mic usage texts: without them macOS kills the .app on camera access.
- Opened from Finder the app has a bare PATH; `main.rs` adds /opt/homebrew/bin and /usr/local/bin so ffmpeg is found.
- The app was called Cutframe: `projects::move_old_data` moves old folders once at startup.
- egui only repaints on events: after a background result arrives, call `request_repaint`.
- Whisper word times: build words from tokens (a leading space starts a word), then `tighten` them onto real sound. Built-in `max_len=1` splitting and DTW times were worse.
