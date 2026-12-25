# Third-party notices

Rusty Cutter is MIT licensed. It is built on the work below. Each keeps its own license.

## Built into the app

- **Rust crates**: about 470, almost all under MIT, Apache-2.0, BSD, Zlib, ISC or Unicode-3.0. The full list with licenses is in `Cargo.lock`; run `cargo metadata` or `cargo about` to print it.
- **whisper.cpp**, through [whisper-rs](https://codeberg.org/tazz4843/whisper-rs) (Unlicense): MIT, (c) The ggml authors. https://github.com/ggml-org/whisper.cpp
- **Symphonia** (audio decoding, through rodio): MPL-2.0, used unmodified. Source: https://github.com/pdeljanov/Symphonia
- **egui default fonts** (through eframe): Hack, Noto Emoji (OFL-1.1) and Ubuntu (Ubuntu Font Licence 1.0).

## Not included, used if installed

- **FFmpeg**: Rusty Cutter runs the `ffmpeg` and `ffprobe` programs you install yourself (for example with Homebrew). FFmpeg is not shipped with the app. FFmpeg is LGPL-2.1+ or GPL-2+, depending on how it was built. https://ffmpeg.org

## Downloaded at your request

- **Whisper speech models** (ggml format): MIT, (c) OpenAI. Downloaded from https://huggingface.co/ggerganov/whisper.cpp when you click "Download speech model".
