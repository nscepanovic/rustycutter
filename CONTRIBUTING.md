# Contributing

Thanks for helping. Bug reports, ideas and pull requests are welcome.

## Setup

```
brew install ffmpeg cmake
cargo run --release
cargo test
```

Optional real-device tests:

```
RUSTYCUTTER_RECORD_TEST=1 cargo test --test record           # 3 s screen + camera recording (needs permissions)
RUSTYCUTTER_SPEECH_TEST=1 cargo test --release --lib speech  # speech to captions (downloads a 150 MB model once)
```

[AGENTS.md](AGENTS.md) has a map of the code and the gotchas we ran into.

## Pull requests

- Keep each change small and focused on one thing.
- `cargo build` with no warnings and `cargo test` passing.
- Preview and export share `src/graph.rs`: change a filter there, not in two places.
- Add a line under `Unreleased` in [CHANGELOG.md](CHANGELOG.md) for anything users will notice.
- No other products' names, logos or assets.

## Releases

1. Move the `Unreleased` notes in CHANGELOG.md under a new version and set `version` in Cargo.toml.
2. Commit, then tag and push: `git tag v0.2.0 && git push --tags`.
3. GitHub Actions builds the Apple Silicon and Intel zips and attaches them to the release.
