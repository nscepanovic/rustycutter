# Changelog

All notable changes to this project are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Clip speed presets from 0.5× to 8× and an exact value from 0.1× to 16×; the speed shows on the clip in the timeline.
- Pick several clips with ⌘ or ⇧ click and move or delete them together; "Move to the playhead" for the selected clips.
- "Put over the video" adds a video, picture or GIF at the playhead, small in a corner on the track above.
- GIFs are pictures: they play over and over for as long as the clip lasts and keep their transparency.

### Changed

- Clips on one track no longer cover each other. A clip dropped into the first half of another goes before it, into the second half after it, and the clips behind move back to make room. A longer clip pushes the ones behind it.

### Fixed

- Sound plays on Bluetooth headsets that take a smaller audio buffer, and follows a new output during playback.
- With videos stacked, the preview no longer flashes the one underneath at the start and at cuts.

## [0.2.0] - 2026-12-26

First release with apps to download, for Apple Silicon (M1 and newer) and Intel Macs.

Download `apple-silicon` for M1 and newer or `intel` for Intel Macs, unzip and move Rusty Cutter to Applications. It needs ffmpeg (`brew install ffmpeg`) and macOS 15 or newer. The app is not notarized by Apple yet: the first time, open it, then go to System Settings > Privacy & Security and click **Open Anyway**.

### Added

- Transitions between video clips: 58 dissolves, iris shapes, slides and wipes, with their length, placed before, on or after the cut. Set from either clip; the timeline length stays the same. A clip on an upper track with nothing next to it blends with the tracks below around its start and its end.
- Copy and paste: Cmd+C on a clip (with its sound) or a text, Cmd+V puts it at the playhead, on the same track when there is room.
- Shift+drag a caption on the timeline to move all captions together.
- Edit your own videos without recording: "Edit videos" on the home screen, "My videos" in a new project, or drop files on the home screen. They go on the timeline in order, music from the start on its own track.

## [0.1.0] - 2026-12-25

First public release, on crates.io only.

### Added

- Record the screen, an app window or the camera, with microphone and computer sound, with live preview and level meters.
- Camera over the screen recording (picture in picture), placed and resized in the preview.
- Projects in folders under `~/Movies/Rusty Cutter`, with autosave.
- Timeline with video, audio, text and caption tracks: add, reorder, lock, hide and mute tracks.
- Trim, split, split all tracks, delete, snapping, undo and redo. Linked picture and sound, with unlink.
- Filmstrip thumbnails on video clips.
- Captions from speech on the Mac (whisper.cpp), from .srt files or typed by hand, with a caption list, timing and styles.
- Text overlays.
- Filters, brightness, contrast, saturation, fades, speed and volume.
- Import video, audio and images by drag and drop.
- Export MP4 up to 4K in 16:9, 9:16, 1:1, 4:3 or the video's own shape.
- Builds for Apple Silicon and Intel Macs.

[Unreleased]: ../../compare/v0.2.0...HEAD
[0.2.0]: ../../releases/tag/v0.2.0
[0.1.0]: https://crates.io/crates/rustycutter/0.1.0
