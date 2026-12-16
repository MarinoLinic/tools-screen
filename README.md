# Shutterpane

[![CI](https://github.com/MarinoLinic/tools-shutterpane/actions/workflows/ci.yml/badge.svg)](https://github.com/MarinoLinic/tools-shutterpane/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

Fast Windows region screenshots, vector markup, pinned captures, and recoverable MP4 screen recording, paired with a scriptable `screen` CLI.

![Shutterpane capture overlay with markup tools and selection actions](docs/screenshots/shutterpane-overlay.png)

## What it does

- **Quick area capture and markup**: Freeze the full virtual desktop at 1:1 physical pixels across DPI-scaled monitors, drag or resize any selection with eight handles, and draw with Pen, Line, Arrow, Rectangle, Ellipse, translucent Highlighter, Text, pixel-mosaic Blur, or numbered Step badges.
- **Full-quality resizeable text**: Click with the Text tool to type directly on the frozen screenshot, toggle a readable dark backdrop pill, double-click existing text to edit, drag the corner handle or scroll the mouse wheel to resize, and export lossless PNG via `resvg` with full Unicode support.
- **Instant copy, save, and pin**: Copy directly to the Windows clipboard (`Ctrl+C`), save with a folder dialog (`Ctrl+S`), quick-save timestamped non-overwriting files (`Ctrl+Shift+S`), or float any cropped capture on top of other windows (`Ctrl+P`) with scroll-wheel zoom.
- **Integrated screen recording**: Record any selected area, full display, or visible window at 15, 24, 30, or 60 fps with optional microphone, system audio, or both via Windows WASAPI. Recording uses fragmented MP4 working sessions and full-decode verification, with a floating control pill excluded from capture.
- **Shared CLI and recovery**: Automate screenshots, recordings, crop/annotation specs, point-focused video zoom, review bundles, byte-limited chat previews, and interrupted recording recovery through `bin\screen.cmd`.

## Views

| Desktop hub | Active recording & floating pill |
| --- | --- |
| ![Shutterpane desktop hub](docs/screenshots/shutterpane-hub.png) | ![Shutterpane active recording state](docs/screenshots/shutterpane-recording.png) |

Floating recording HUD (`WDA_EXCLUDEFROMCAPTURE` keeps it out of recordings):

![Shutterpane floating recording pill](docs/screenshots/shutterpane-hud.png)

## Overlay shortcuts

| Shortcut | Action |
| --- | --- |
| `Print Screen` | Trigger area screenshot overlay (when tray resident is running) |
| `Shift+Print Screen` | Trigger overlay pre-selected to the primary monitor (when tray resident is running) |
| `V` `P` `L` `A` `R` `O` `H` `T` `B` `N` | Switch tool (Select, Pen, Line, Arrow, Rect, Ellipse, Highlight, Text, Blur, Step) |
| `Shift` + drag | Snap Line/Arrow to 45 degrees; constrain Rect/Ellipse to 1:1 |
| `Mouse Wheel` | Resize active text font size or stroke width |
| `Ctrl+A` | Select the full screen |
| `Ctrl+C` | Copy annotated selection to clipboard |
| `Ctrl+S` / `Ctrl+Shift+S` | Save As dialog / Quick Save lossless PNG |
| `Ctrl+R` | Start recording the selected region |
| `Ctrl+P` | Pin selection as an always-on-top floating window |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo annotation edit |
| `Delete` / `Backspace` | Delete selected annotation |
| `Esc` | Exit text input, clear selection, or cancel capture |

## Install on Windows

Prerequisites:

- **Rust 1.95+** (with a working Windows toolchain)
- **Python 3.12** (no third-party Python packages required)
- **FFmpeg** and **FFprobe** on `PATH`

Build and install the desktop app, shortcuts (`%LOCALAPPDATA%\Programs\Shutterpane\Shutterpane.exe`, Start Menu, Desktop, and Startup `--tray` icon), and launch the lightweight system tray listener:

```powershell
.\install-desktop.ps1
```

If Windows opens Snipping Tool instead of letting Shutterpane claim `Print Screen`, pass `-ClaimPrintScreen` once (sets `PrintScreenKeyForSnippingEnabled = 0` under `HKCU\Control Panel\Keyboard`), or skip the tray resident with `-NoStartup -NoLaunchTray`. Uninstall later with:

```powershell
.\uninstall-desktop.ps1
```

Optionally add `bin\` to your user `PATH` so `screen` works from any terminal:

```powershell
.\Setup.cmd
```

Press **Print Screen** anytime (left-click the tray icon for area capture, right-click for Hub/Recording/Exit), double-click **Shutterpane** on your Desktop, run **ScreenTools.cmd** in the repository folder, or run `screen capture`.

## CLI usage

```powershell
screen doctor --print-json
screen windows --print-json
screen capture
screen screenshot --region 0 0 640 360 --output "C:\Captures\region.png" --print-json
screen record --duration 10 --fps 30 --audio both --output "C:\Captures\demo.mp4" --print-json
screen annotate "C:\Captures\screen.png" --spec "C:\Captures\notes.json" --output "C:\Captures\review.png" --print-json
screen recover "C:\Captures\.screen-work\SESSION" -o "C:\Captures\recovered.mp4" --print-json
screen review --manifest review-input.json --print-json
screen chat-preview REVIEW_DIR -o preview.html --print-json
```

Commands keep the caller's working directory and refuse to overwrite existing outputs. Odd video dimensions are padded by at most one pixel for H.264. Recordings write fragmented media under `.screen-work/<session>` beside the output and publish only after full video and audio decoding passes. See [docs/RECORDING_RECOVERY.md](docs/RECORDING_RECOVERY.md), [ANNOTATIONS.md](ANNOTATIONS.md), [HANDOFFS.md](HANDOFFS.md), and [AI_USAGE.md](AI_USAGE.md).

Saved screenshots and recordings share `screen annotate` for crop, text, arrows, highlights, shapes, symbols, and point-focused zoom:

![Full frame before annotations](docs/screenshots/annotation-before.png)

![Annotated frame during point-focused zoom](docs/screenshots/annotation-zoom.png)

## Privacy and local execution

All capture, annotation, clipboard export, audio mixing, and video encoding run locally on your machine. When installed with default options, `Shutterpane.exe --tray` runs solely as a lightweight local Win32 tray icon listening for `Print Screen` and `Shift+Print Screen` (opt out with `-NoStartup -NoLaunchTray` or remove with `.\uninstall-desktop.ps1`). No network listener is opened, and nothing is uploaded. Preferences (`settings.json`) stay in `%LOCALAPPDATA%\Shutterpane`.

## Development

```powershell
cargo test --locked --lib
python -X utf8 -m unittest discover -s tests -v
```

## License

[MIT](LICENSE)
