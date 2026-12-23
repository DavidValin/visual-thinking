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

Runs on Linux, Windows and macOS. Written in Rust with
[egui/eframe](https://github.com/emilk/egui); everything stays vector until
you export.

* [⬇️ Download](https://github.com/DavidValin/visual-thinking/releases) (Linux, Windows and macOS)
* [🛠 Build from source](#building)
* [⌨️ Shortcuts](#shortcuts)

![Visual Thinking screenshot](preview.png)

## Layout

```
┌────────────────┬──────────────────────────────────────────────────┐
│ Library  [+ …] │ [select][pen][line][dotted][arrow][circle][rect] │
│ (Main      ▾)  │ colour · width · fill · Add to library · Delete  │
│ [search…     ] ├──────────────────────────────────────────────────┤
│ ┌────┐ ┌────┐  │                                                  │
│ │    │ │    │  │                  canvas                          │
│ └────┘ └────┘  │                                                  │
│  box    arrow  │                                                  │
└────────────────┴──────────────────────────────────────────────────┘
```

* **Left bar** – image libraries. "Main" exists by default; create more with
  `+`. Every image has a name; the search box filters by it. Click an image to
  insert it at the centre of the view, or drag it onto the canvas. Right-click
  for rename / delete.
  Libraries can be shared: the `…` menu (and the File menu) has **Export
  library…**, which writes the current library to a `.vtlib` JSON file, and
  **Import library…**, which adds such a file as a new library.
  A placed image is one movable object; right-click it and choose
  **Detach shapes** to split it back into the original editable shapes. The
  right-click menu also offers group, duplicate, bring to front / send to
  back, delete and add to library.
* **Canvas** – draw with the pen, highlighter, lines, dotted lines, arrows,
  circles and squares, or erase. Pick the select tool, click or box-select shapes, and press
  **Add to library** (Ctrl+L) to store them as a named vector image.
* **Export** – `File ▸ Export PNG…` / `Export PDF…` (also in the tool strip).
  The PDF is true vector output. PNG scale is adjustable in the File menu and
  in Preferences.
* **Highlighter** – a fat, translucent marker with flat caps, like the real
  thing. Hover or click the highlighter button for the pen list; five pens come
  by default (yellow, green, red, gray, black). Each pen's colour, opacity and
  width are editable in **Settings** (button at the end of the tool strip, or
  Ctrl+,), where pens can also be added, removed or restored.
* **Eraser** – hover or click the eraser button to pick a type:
  *Stroke eraser* rubs away just the parts of pen and highlighter strokes you
  touch (also inside placed images) and removes other shapes whose outline you
  touch; *Shape eraser* removes anything touched, whole; *Area eraser* drags a
  box and removes everything fully inside it. Eraser size is in Settings.
* **Smooth ink** – freehand strokes are stored as the points you drew and
  rendered as a Catmull-Rom spline (cubic Béziers) everywhere: on the canvas,
  in thumbnails, and as real curves in the PNG and PDF exports.
* **Settings** (tool strip button, `Edit ▸ Settings…`, or Ctrl+,) – highlighter
  pens, eraser type and size, the drawing cursor
  (a single black dot, the system crosshair, or hidden), its size, the grid and
  the PNG export scale. Settings are saved automatically to the per-user
  configuration directory:
  `~/.config/visualthinking/settings.json` on Linux,
  `~/Library/Application Support/com.davidvalin.VisualThinking/settings.json`
  on macOS, `%APPDATA%\davidvalin\VisualThinking\config\settings.json` on
  Windows.

Library data is stored as JSON in the platform data directory
(e.g. `~/.local/share/visualthinking/libraries.json` on Linux,
`%APPDATA%\davidvalin\VisualThinking\data` on Windows,
`~/Library/Application Support/com.davidvalin.VisualThinking` on macOS).
Canvases are saved as `.vthink` JSON files.

## Shortcuts

| Action | Keys |
| --- | --- |
| Tools | `V` select, `P` pen, `H` highlighter, `L` line, `D` dotted, `A` arrow, `O` circle, `R` rectangle, `E` eraser |
| Constrain (45°, square, circle) | hold `Shift` while drawing |
| Resize selection | `Shift` + drag a selected shape (uniform, anchored at the opposite corner) |
| Pan | scroll, middle/right-drag, or `Space` + drag |
| Zoom | `Ctrl` + scroll, `Ctrl` `+` / `-`, `Ctrl 0` reset, `Ctrl 1` fit |
| Select all / Delete | `Ctrl A` / `Del` |
| Duplicate | `Ctrl D` |
| Group / Detach shapes | `Ctrl G` / `Ctrl Shift G` (or right-click a placed image ▸ Detach shapes; double-click also detaches) |
| Undo / Redo | `Ctrl Z` / `Ctrl Shift Z` |
| Add selection to library | `Ctrl L` |
| New / Open / Save / Save as | `Ctrl N` / `Ctrl O` / `Ctrl S` / `Ctrl Shift S` |
| Export PNG / PDF | `Ctrl E` / `Ctrl Shift E` |
| Settings | `Ctrl ,` |

On macOS use `Cmd` instead of `Ctrl`.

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
scripts/package.sh               # Linux:  dist/visual-thinking-0.2.0-linux-x86_64
scripts/package.sh --universal   # macOS:  dist/visual-thinking-0.2.0-macos-universal
scripts/package.sh --windows     # Linux host: also cross-compiles the Windows .exe with Zig
```

```powershell
scripts\package.ps1              # Windows: dist\visual-thinking-0.2.0-windows-x86_64.exe
```

The Windows cross-build from Linux needs [Zig](https://ziglang.org/download/)
on the `PATH` and installs `cargo-zigbuild` on first use. macOS binaries can
only be built on a Mac (Apple's SDK is required for linking).

`.github/workflows/release.yml` builds all three on GitHub-hosted runners and
attaches them (plus a `SHA256SUMS.txt`) to a GitHub Release whenever you push a
tag such as `v0.2.0`. The tag must match the `version` in `Cargo.toml`:

```sh
git tag v0.2.0 && git push origin v0.2.0
```

### Tests and checks

```sh
cargo test                   # unit tests + headless UI tests
cargo clippy --all-targets   # lints
cargo fmt                    # formatting
```

Regenerate the README screenshot (a real render of the UI, no display needed)
and the icon:

```sh
VT_PREVIEW_PATH=preview.png cargo test preview_screenshot
cargo run --example gen_icon
```

## Project structure

| File | Purpose |
| --- | --- |
| `src/model.rs` | Vector model: points, colours, shapes, bounding boxes, hit-testing |
| `src/render.rs` | `Renderer` trait and the egui backend; shared by canvas, thumbnails and exports |
| `src/export.rs` | PNG rasteriser (tiny-skia) and a dependency-free PDF writer |
| `src/library.rs` | Libraries and library items, JSON persistence |
| `src/settings.rs` | User settings (highlighter pens, eraser, cursor, grid, PNG scale), JSON in the OS config dir |
| `src/app.rs` | The UI: menus, tool strip, canvas interaction, library panel, dialogs |
| `src/preview.rs` | Software rasteriser used by tests to render `preview.png` headlessly |
| `examples/gen_icon.rs` | Generates `assets/icon.png` (logo and window icon) |
| `src/main.rs` | Window setup |

## Author

David Valin Cabrera · hola@davidvalin.com · [www.davidvalin.com](https://www.davidvalin.com)
