# Rusty Cutter

A simple, fast, open-source video editor for macOS. Record your screen and camera, cut, add captions, export. Native, offline, written in Rust.

## Features

- **Record** your screen, a single app window or your camera, with microphone and computer sound. Live preview and sound level meters before and during recording.
- **Camera over the screen** (picture in picture): drag to place, scroll or pull a corner to resize.
- **Timeline with tracks**: as many video and audio tracks as you need, plus text and caption tracks. Reorder tracks, lock them, hide video, mute audio.
- **Edit**: trim, split one clip or all tracks at once, delete, snap to edges, undo and redo. Picture and sound stay linked until you unlink them.
- **Captions**: generated from speech on your Mac (whisper.cpp), imported from an .srt file or typed by hand. Edit the text and timing, style colors, outline, background and the spoken word.
- **Text** overlays with size, color and background.
- **Look**: filters (B&W, Vivid, Faded, Moody), brightness, contrast, saturation, fades, speed 0.25x to 4x, volume.
- **Music and voice-over** on their own audio tracks.
- **Export** MP4 up to 4K in 16:9, 9:16, 1:1, 4:3 or the shape of your video.
- Projects in folders, autosave.

## Install

1. Install ffmpeg: `brew install ffmpeg` (see [Homebrew](https://brew.sh)).
2. Download the zip for your Mac from [Releases](../../releases): `apple-silicon` for M1 and newer, `intel` for Intel Macs.
3. Unzip and move **Rusty Cutter** to Applications.
4. The app is not notarized by Apple yet. The first time, open it, then go to System Settings > Privacy & Security and click **Open Anyway**.

Requires macOS 15 or newer.

## Build from source

```
brew install ffmpeg cmake
cargo run --release
cargo test
```

`scripts/bundle.sh` builds `dist/Rusty Cutter.app` and a zip of it.

## Use

- Projects live in `~/Movies/Rusty Cutter`, one folder each. `rustycutter <project folder>` opens one directly.
- Shortcuts: Space play/pause, S split, Shift+S split all tracks, Delete remove, Cmd+Z undo, Shift+Cmd+Z redo, arrows step frames.

## Privacy

Everything runs on your Mac. Nothing is uploaded. The only network request is the one-time download of the speech model you pick (from Hugging Face), into `~/Library/Application Support/Rusty Cutter/models`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

MIT, see [LICENSE](LICENSE). Third-party licenses: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
