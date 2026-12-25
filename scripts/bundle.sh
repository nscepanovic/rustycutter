#!/bin/sh
# Builds "Rusty Cutter.app" and a zip of it in dist/.
# Usage: scripts/bundle.sh [target]   e.g. aarch64-apple-darwin or x86_64-apple-darwin
set -eu
cd "$(dirname "$0")/.."
target="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case "$target" in
  aarch64-*) arch=apple-silicon ;;
  x86_64-*) arch=intel ;;
  *) arch="$target" ;;
esac

cargo build --release --target "$target"

app="dist/Rusty Cutter.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "target/$target/release/rustycutter" "$app/Contents/MacOS/"
sed "s/VERSION/$version/g" packaging/Info.plist > "$app/Contents/Info.plist"
# Ad-hoc signature: required on Apple Silicon, and keeps camera and mic permissions working.
codesign --force --sign - "$app"

zip="dist/RustyCutter-$version-macos-$arch.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
