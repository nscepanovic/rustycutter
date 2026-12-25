<h1 align="center">Rusty Cutter</h1>

<p align="center">
  <b>Record your screen and camera, cut, add captions, export.</b><br>
  A simple, fast, open-source video editor for macOS. Native, offline, written in Rust.
</p>

<p align="center">
  <a href="https://github.com/nscepanovic/rustycutter/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/nscepanovic/rustycutter?label=download&labelColor=232326&color=7c5cff"></a>
  <img alt="macOS 15+, Apple silicon and Intel" src="https://img.shields.io/badge/macOS_15+-Apple_silicon_|_Intel-3d3d44?labelColor=232326">
  <a href="https://github.com/nscepanovic/rustycutter/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/nscepanovic/rustycutter/ci.yml?branch=main&label=CI&labelColor=232326"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/nscepanovic/rustycutter/releases/latest"><img alt="Download for macOS" src="https://img.shields.io/badge/Download_for_macOS-7C5CFF?style=for-the-badge&logo=apple&logoColor=white"></a>
</p>

<img alt="Rusty Cutter editor: preview with captions and a camera over the screen, and a timeline with caption, text, two video and two audio tracks" src="docs/readme/editor.png" width="100%">

<table>
  <tr>
    <td width="50%"><img alt="Captions panel: caption list with times and characters per second" src="docs/readme/captions.png"></td>
    <td width="50%"><img alt="Caption style: words at once, size, color and the spoken word highlight" src="docs/readme/caption-style.png"></td>
  </tr>
  <tr>
    <td align="center">Captions from speech, an .srt file or typed by hand</td>
    <td align="center">Style them, highlight the spoken word</td>
  </tr>
</table>

## Features

- **Record** your screen, a single app window or your camera, with microphone and computer sound. Live preview and sound level meters before and during recording.
- **Or bring your own videos**: no recording needed. Pick or drop video, picture and music files and they land on the timeline in order.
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

Or install with Cargo: `brew install ffmpeg cmake && cargo install rustycutter`, then run `rustycutter`. Building needs Xcode 26 or its Command Line Tools.

## Build from source

Needs Xcode 26 or its Command Line Tools (macOS 26 SDK). The app itself runs on macOS 15+.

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
