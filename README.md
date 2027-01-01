# ASCII Cam

Turn your webcam into a live, animated ASCII picture in a native desktop window.

Built in Rust with [egui/eframe](https://github.com/emilk/egui) for the window and
[nokhwa](https://github.com/l1npengtul/nokhwa) for webcam capture. The picture updates in
real time, every effect can be tweaked live while it runs, and you can save snapshots
(PNG + TXT) or record the animation as an animated GIF.

## Features

- **Live webcam to ASCII** at up to 30 fps, rendered with a crisp 8x8 bitmap font.
- **Live editing controls**
  - Character ramp: pick a preset (`Standard`, `Blocks`, `Dense`, `Minimal`) or type your own characters.
  - Grid width from 40 to 200 characters; the height follows the camera aspect ratio.
  - Brightness and contrast.
  - Invert ramp, ordered dithering (Bayer 4x4), horizontal mirror.
  - Color modes: `Mono`, `Green` (terminal look), `Amber`, or `Color` (per-cell color taken from the webcam).
- **Save snapshot**: writes the current picture as `.png` and the character grid as `.txt`.
- **Record GIF**: records the rendered ASCII animation to an infinitely looping GIF at 10 fps.
- **Test pattern source**: an animated built-in pattern you can use without a webcam, or when the camera is busy.
- **Camera format fallback**: tries several common uncompressed formats and resolutions automatically.
- **Resilient by design**: capture runs on its own thread, errors are shown in the window instead of
  crashing, and the pixel pipeline is covered by unit tests.
- **No C toolchain required**: the webcam decoding path is pure Rust (no OpenCV, NASM, or CMake needed).

## Requirements

- Windows 10 or 11 (developed and tested on Windows with MSVC Rust).
- Rust 1.95 or newer (developed with Rust 1.99, edition 2024).
- A webcam is optional — the built-in test pattern works without one.

Linux (V4L2) and macOS (AVFoundation) dependency wiring is included, but only Windows has been
built and tested so far.

## Run

```powershell
# Clone / enter the project, then:
cargo run

# Start with the animated test pattern instead of the webcam:
cargo run -- --test-pattern
```

Release build:

```powershell
cargo build --release
.\target\release\ascii_cam.exe
```

The first build downloads and compiles the dependencies (wgpu/egui, nokhwa, etc.) and can take a
few minutes. Subsequent builds are fast.

## Using the app

The window has a control panel on the left and the live picture on the right. All changes apply
immediately.

| Section | Control | What it does |
| --- | --- | --- |
| Camera | `Webcam` / `Test pattern` | Switches the video source. |
| Camera | `Camera index` (0-9) | Selects which camera device to open. |
| Camera | `Reconnect` | Restarts capture with the current source/index. |
| Characters | Preset dropdown | Loads a ready-made character ramp. |
| Characters | Ramp text field | Any text you type is used as the dark-to-bright ramp, e.g. ` .:-=+*#%@`. |
| Characters | `Grid width (chars)` | Number of ASCII columns (40-200). |
| Image | `Brightness`, `Contrast` | Adjusts tone before mapping to characters. |
| Image | `Invert ramp` | Swaps dark and bright characters. |
| Image | `Ordered dithering (Bayer 4x4)` | Smooths gradients by mixing ramp levels. |
| Image | `Mirror horizontally` | Flips the picture left-to-right. |
| Color | `Mono` / `Green` / `Amber` / `Color` | Character color style. `Color` uses the webcam's own colors. |
| Export | `Save snapshot` | Saves the current picture as PNG and TXT. |
| Export | `Record GIF` / `Stop recording` | Starts/stops GIF recording; shows a live frame counter. |

The panel also shows the current capture status (connecting, active camera format, or an error
message) and the result of the last save/record action.

## Output files

Files are written next to the working directory, in two folders created on demand:

- `snapshots/ascii_<timestamp>.png` — the rendered ASCII picture (8x8 pixels per character).
- `snapshots/ascii_<timestamp>.txt` — the raw character grid, one line per text row.
- `recordings/ascii_<timestamp>.gif` — the recorded animation (10 fps, loops forever).

Notes:

- If you change the grid width while recording, recording stops automatically and the GIF is
  finalized with the frames captured so far.
- If you stop recording before any frame was captured, no file is written.
- Both folders and `target/` are ignored by git via `.gitignore`.

## How it works

```text
webcam thread (nokhwa) ─┐
                        ├─► RgbFrame ─► ascii.rs ─► AsciiFrame ─► render.rs ─► RGBA pixels
test pattern thread ────┘   (latest)    luma, ramp   chars + fg     font8x8     │
                          color, dither                                   ┌────┴─────┐
                                                                          ▼          ▼
                                                                 egui texture   PNG / TXT
                                                                 (window view)   GIF frames
```

1. `camera.rs` opens the camera on a dedicated thread (or generates the animated test pattern) and
   publishes the latest RGB frame into a shared slot, then asks egui to repaint.
2. `ascii.rs` is a pure function: it averages each source block, computes luminance, applies
   brightness/contrast/invert/dither, picks a ramp character, and chooses the character color for
   the selected color mode. Mirroring is just a column index flip.
3. `render.rs` rasterizes the character grid into an RGBA buffer using the public-domain `font8x8`
   bitmap fonts (basic Latin plus block/box drawing glyphs; unknown characters fall back to `?`).
4. `app.rs` uploads that buffer as a single nearest-filtered egui texture and draws it scaled to fit
   the window, alongside the control panel.
5. `export.rs` writes the PNG + TXT snapshot; `record.rs` converts frames to RGB and appends them to
   a looping GIF with per-frame palettes.

## Camera notes & troubleshooting

- **Automatic format negotiation** — the camera is opened with the first format that works, in this
  order: YUYV 640x480, NV12 640x480, YUYV 1280x720, NV12 1280x720, RAWBGR 640x480, YUYV 320x240,
  then any remaining supported uncompressed format.
- **MJPEG-only cameras are not supported.** JPEG decoding (`mozjpeg`) was intentionally left out to
  keep the build pure Rust with no NASM/CMake dependency. Standard USB/built-in webcams normally
  expose YUYV or NV12; if yours only exposes MJPEG you will see a capture error in the panel.
- **Camera is busy** — close other apps using the webcam (browser tabs, video calls) and press
  `Reconnect`. Or pick a different `Camera index`.
- **No webcam / permission denied** — switch the source to `Test pattern` to keep exploring the
  effects and exports.
- **Window opens but no picture** — wait a moment for the camera to initialize; the status line
  under "Camera" shows whether it is connecting, running (with resolution/fps/format), or failed.

## Project structure

```text
ascii_cam/
├── Cargo.toml
├── README.md
└── src/
    ├── main.rs      # eframe entry point, window options, --test-pattern flag
    ├── app.rs       # AsciiCamApp: state, egui panels, recording/snapshot actions
    ├── ascii.rs     # frame -> character grid conversion + unit tests
    ├── camera.rs    # capture thread, format fallback, test pattern generator
    ├── render.rs    # font8x8 glyph rasterizer -> RGBA buffer + unit tests
    ├── export.rs    # snapshot writer (PNG + TXT)
    └── record.rs    # GIF recorder (start/append/finalize)
```

## Tests and quality checks

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

The 20 unit tests cover ramp mapping, grid dimensions, invert, mirror, brightness clamping,
dithering, color normalization, glyph rendering/layout, the animated test pattern, snapshot output,
and GIF file creation — none of them require a webcam.

## Dependencies

| Crate | Purpose |
| --- | --- |
| `eframe` / `egui` 0.38 | Native window, GUI controls, texture rendering (wgpu backend). |
| `nokhwa` 0.10 (native input feature only) | Webcam capture via Media Foundation on Windows, V4L2 on Linux, AVFoundation on macOS. Default MJPEG/`mozjpeg` decoding is disabled. |
| `font8x8` 0.3 | 8x8 bitmap glyphs used to rasterize ASCII characters. |
| `image` 0.25 (PNG only) | PNG snapshot encoding. |
| `gif` 0.14 | Animated GIF encoding with color quantization. |
| `chrono` 0.4 | Timestamps for snapshot and recording file names. |

## Push to GitHub

```powershell
git init
git add .
git commit -m "Initial commit: ASCII Cam"
git branch -M main
git remote add origin https://github.com/<your-username>/ascii_cam.git
git push -u origin main
```

`.gitignore` already excludes `target/`, `snapshots/`, and `recordings/`.

## License

No license file is included yet. Add one (for example MIT or Apache-2.0) before publishing if you
want others to be able to reuse the code.
