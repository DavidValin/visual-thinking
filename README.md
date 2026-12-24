<p align="center">
  <img src="assets/icon.png" width="128" height="128" alt="Visual Thinking" />
</p>

<h1 align="center">Visual Thinking</h1>

<p align="center">
  <strong>Sketch ideas on a vector canvas. Keep the good parts in a library.</strong><br />
  Pen, highlighter, arrows and shapes. Reusable image libraries. PDF and PNG export.
</p>

<p align="center">
  <a href="https://github.com/DavidValin/visual-thinking/releases"><img src="https://img.shields.io/github/v/release/DavidValin/visual-thinking?style=flat&label=release&color=brightgreen" alt="Latest release" /></a>
  <a href="https://github.com/DavidValin/visual-thinking"><img src="https://img.shields.io/github/stars/DavidValin/visual-thinking?style=flat&logo=github&label=Star" alt="GitHub stars" /></a>
  <a href="https://github.com/DavidValin/visual-thinking/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/DavidValin/visual-thinking/release.yml?style=flat&label=build" alt="Build" /></a>
</p>

<p align="center">
  <a href="https://www.davidvalin.com"><strong>https://www.davidvalin.com</strong></a>
</p>

A small, fast desktop app for thinking visually: sketch on an infinite vector
canvas, turn any selection into a reusable image, keep those images in
searchable libraries, and export the result as PDF or PNG.

Runs on Linux, Windows and macOS. Written in Rust with the
[iced](https://iced.rs) GUI toolkit; everything stays vector until you export.

* [⬇️ Download](https://github.com/DavidValin/visual-thinking/releases) (Linux, Windows and macOS)
* [🛠 Build from source](#building)

![Visual Thinking screenshot](preview.png)

## Building

All platforms need a Rust toolchain (stable, 1.82 or newer) from
<https://rustup.rs> and a C linker. The commands below produce an optimised
binary in `target/release/`.

### Linux

```sh
# 1. C toolchain + runtime libraries (Debian / Ubuntu)
sudo apt install build-essential curl libxkbcommon0 libgl1 libwayland-client0 xdg-desktop-portal
#    Fedora:   sudo dnf install gcc libxkbcommon mesa-libGL wayland xdg-desktop-portal
#    Arch:     sudo pacman -S base-devel libxkbcommon mesa wayland xdg-desktop-portal

# 2. Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# 3. Build and run
cargo build --release
./target/release/visual-thinking
```

The graphics and windowing libraries are loaded at runtime, so no `-dev`
packages are required to compile. File dialogs use the XDG desktop portal
(`xdg-desktop-portal` plus the GNOME/KDE/wlr backend your desktop provides).
If you would rather use GTK dialogs, change the `rfd` features in
`Cargo.toml` to `["gtk3"]` and install `libgtk-3-dev`.

### Windows

```powershell
# 1. Visual Studio Build Tools (select "Desktop development with C++")
winget install Microsoft.VisualStudio.2022.BuildTools

# 2. Rust (MSVC toolchain)
winget install Rustlang.Rustup
rustup default stable-x86_64-pc-windows-msvc

# 3. Build and run (open a new terminal first so PATH is updated)
cargo build --release
.\target\release\visual-thinking.exe
```

Release builds hide the console window; debug builds (`cargo run`) keep it
for log output.

### macOS

```sh
# 1. Xcode command-line tools (compiler and linker)
xcode-select --install

# 2. Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# 3. Build and run (native: Apple Silicon or Intel, whichever you are on)
cargo build --release
./target/release/visual-thinking
```

Universal binary that runs on both Apple Silicon and Intel Macs:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create -output visual-thinking \
  target/aarch64-apple-darwin/release/visual-thinking \
  target/x86_64-apple-darwin/release/visual-thinking
```

### Cross-compiling Windows binaries from Linux (optional, untested)

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# -> target/x86_64-pc-windows-gnu/release/visual-thinking.exe
```

### Packaging release binaries

`scripts/package.sh` (Linux, macOS) and `scripts/package.ps1` (Windows) build
a release binary and copy it to `dist/` named
`visual-thinking-<version>-<os>-<arch>`, with the version read from
`Cargo.toml`:

```sh
scripts/package.sh               # Linux:  dist/visual-thinking-0.3.0-linux-x86_64
scripts/package.sh --universal   # macOS:  dist/visual-thinking-0.3.0-macos-universal
scripts/package.sh --windows     # Linux host: also cross-compiles the Windows .exe with Zig
```

```powershell
scripts\package.ps1              # Windows: dist\visual-thinking-0.3.0-windows-x86_64.exe
```

The Windows cross-build from Linux needs [Zig](https://ziglang.org/download/)
on the `PATH` and installs `cargo-zigbuild` on first use. macOS binaries can
only be built on a Mac (Apple's SDK is required for linking).

`.github/workflows/release.yml` builds all three on GitHub-hosted runners and
attaches them (plus a `SHA256SUMS.txt`) to a GitHub Release whenever you push a
tag such as `v0.3.0`. The tag must match the `version` in `Cargo.toml`:

```sh
git tag v0.3.0 && git push origin v0.3.0
```

### Tests and checks

```sh
cargo test                   # unit tests + headless UI tests (iced_test, Rust 1.88+)
VT_UI_SNAPSHOT_DIR=/tmp/vt cargo test ui_tests   # also saves the rendered PNGs
cargo clippy --all-targets   # lints
cargo fmt                    # formatting
```

Regenerate the icon with `cargo run --example gen_icon`.

## Touch screens and pens

The canvas accepts touch input: a finger or a stylus that the system reports
as touch draws exactly like the left mouse button (the first contact draws,
extra fingers are ignored). Graphics tablets and pens that the system reports
as a mouse work as well. On Wayland, a dedicated tablet pen may send no events
at all to the app, because the toolkit does not support the Wayland tablet
protocol yet; logging in to an X11 session, or using the pen as a touch
device, works around that.

## Troubleshooting: blank canvas or missing tool icons

The canvas, the tool icons and the library thumbnails are all drawn as GPU
geometry by iced's `wgpu` renderer. Buttons and text use different pipelines,
so on a machine with a problematic graphics driver (old Intel/Mesa, NVIDIA
without Vulkan, virtual machines, remote desktops) it is possible for the rest
of the window to look fine while nothing you draw appears and the icons are
empty. Try these, in order, until it works:

```sh
# 1. Software renderer (tiny-skia); always works, slightly slower.
./visual-thinking --software            # or: ICED_BACKEND=tiny-skia ./visual-thinking

# 2. Keep the GPU but switch wgpu from Vulkan to OpenGL.
./visual-thinking --gl                  # or: WGPU_BACKEND=gl ./visual-thinking

# 3. Keep the GPU but turn off multisample antialiasing of the geometry.
./visual-thinking --no-antialiasing     # or: VT_ANTIALIASING=0 ./visual-thinking
```

`./visual-thinking --help` lists the options. The flags work on Windows and
macOS too (`visual-thinking.exe --software`). If one of them fixes it, the
problem is the graphics driver rather than the app; a `.desktop` file or
shortcut can carry the flag permanently.

The binaries published by the release workflow use the GPU (`wgpu`) by
default. To build a binary that defaults to `--software` instead (the
`software-renderer` cargo feature; `--gpu` still switches it back):

```sh
cargo build --release --features software-renderer
# or, for the packaged files in dist/:
CARGO_FLAGS="--features software-renderer" scripts/package.sh
```

Under the software renderer the menus and context menus have no drop shadow:
iced 0.14's tiny-skia backend repaints a shadow without clipping it to the
area being redrawn, so with a shadow every hover over a menu item darkened the
popup a little more until it was solid black (iced issue #2339).

## Author

David Valin Cabrera · hola@davidvalin.com · [www.davidvalin.com](https://www.davidvalin.com)
