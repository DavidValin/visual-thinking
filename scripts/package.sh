#!/usr/bin/env bash
# Build a release binary and copy it to dist/ as visual-thinking-<version>-<os>-<arch>.
#
#   scripts/package.sh              native build for this machine
#   scripts/package.sh --windows    additionally cross-compile for Windows (Linux host, needs cargo-zigbuild + zig)
#   scripts/package.sh --universal  macOS only: build a universal (arm64 + x86_64) binary
#
# Extra cargo flags can be passed in CARGO_FLAGS, e.g.
#   CARGO_FLAGS="--features software-renderer" scripts/package.sh
# to build a binary that defaults to --software (the release workflow builds
# GPU-default binaries, i.e. without this flag).
set -euo pipefail
cd "$(dirname "$0")/.."

NAME=visual-thinking
# shellcheck disable=SC2206
FLAGS=(${CARGO_FLAGS:-})
T=${CARGO_TARGET_DIR:-target}
VERSION=$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
mkdir -p dist

case "$(uname -s)" in
  Linux)  OS=linux ;;
  Darwin) OS=macos ;;
  MINGW*|MSYS*|CYGWIN*) OS=windows ;;
  *) OS=$(uname -s | tr '[:upper:]' '[:lower:]') ;;
esac
case "$(uname -m)" in
  x86_64|amd64) ARCH=x86_64 ;;
  arm64|aarch64) ARCH=arm64 ;;
  *) ARCH=$(uname -m) ;;
esac

build_native() {
  cargo build --release ${FLAGS[@]+"${FLAGS[@]}"}
  local out="dist/$NAME-$VERSION-$OS-$ARCH"
  if [ "$OS" = windows ]; then
    cp "$T/release/$NAME.exe" "$out.exe"; echo "-> $out.exe"
  else
    cp "$T/release/$NAME" "$out"; chmod +x "$out"; echo "-> $out"
  fi
}

build_universal_macos() {
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  cargo build --release --target aarch64-apple-darwin ${FLAGS[@]+"${FLAGS[@]}"}
  cargo build --release --target x86_64-apple-darwin ${FLAGS[@]+"${FLAGS[@]}"}
  local out="dist/$NAME-$VERSION-macos-universal"
  lipo -create -output "$out" \
    "$T/aarch64-apple-darwin/release/$NAME" \
    "$T/x86_64-apple-darwin/release/$NAME"
  chmod +x "$out"; echo "-> $out"
}

build_windows_cross() {
  rustup target add x86_64-pc-windows-gnu
  command -v cargo-zigbuild >/dev/null || cargo install cargo-zigbuild
  cargo zigbuild --release --target x86_64-pc-windows-gnu ${FLAGS[@]+"${FLAGS[@]}"}
  local out="dist/$NAME-$VERSION-windows-x86_64.exe"
  cp "$T/x86_64-pc-windows-gnu/release/$NAME.exe" "$out"; echo "-> $out"
}

if [ "${1:-}" = "--universal" ] && [ "$OS" = macos ]; then
  build_universal_macos
else
  build_native
fi
if [ "${1:-}" = "--windows" ]; then
  build_windows_cross
fi
