# Shutterpane

[![CI](https://github.com/MarinoLinic/tools-shutterpane/actions/workflows/ci.yml/badge.svg)](https://github.com/MarinoLinic/tools-shutterpane/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

Fast Windows region screenshots, vector markup, pinned captures, and recoverable MP4 screen recording, paired with a scriptable `screen` CLI.

Press **Print Screen** and drag a box. Choose **Copy** or **Save** for a screenshot. For video, choose **Record** or press **Ctrl+R**. The selected area stays at normal brightness while the rest of the desktop dims. You can still click outside the recording. The dimming and screenshot annotations stay out of the video.

Wait for the red dot, then use **Stop** on the floating bar. The hub returns after verification. In Session Captures, **Open** plays the MP4 and **Folder** opens its location. The **Open** button beside Recordings opens the current output folder. Set the frame rate, audio source and recording folder in the hub before capturing. Audio starts off by default.

![Shutterpane capture overlay with markup tools and selection actions](docs/screenshots/shutterpane-overlay.png)

## What it does

- **Select and annotate** a region at full resolution. Resize it with eight handles. Draw freehand, add lines and arrows, number steps, or highlight with a straight stripe, box, or freehand stroke.
- **Edit text and fills** by selecting a label, rectangle, or ellipse and changing its background color and opacity. Press **T** to add text. Choose Segoe UI, Segoe Bold, Georgia, or Consolas from the font menu. Shutterpane remembers the last font you used. Double-click a label with Select to edit it. Labels grow as you type. Drag the side handle to set a width or the corner to resize the text. Each line stays horizontally centered, and the whole block stays vertically centered.
- **Choose colors** with the color dot. **Apply** sets the current color, **Add** also saves a swatch, and **Reset** restores the defaults. Text has five paired ink and background presets. It starts with near-white on dark slate.
- **Redact sensitive pixels** with **B**. Cover the entire secret with **Noise** or **Solid**. Both replace the original screenshot pixels in the exported image. **Mosaic** is a visual effect and can reveal text. No screenshot markup protects live recordings.
- **Copy, save, or pin** a screenshot. The first **Ctrl+S** asks for a folder. Later saves create timestamped PNGs there. To switch folders, use **Browse** next to Screenshots in the hub. Pinned images stay above other windows and zoom with the scroll wheel.
- **Record an area, display, or window** at 15, 24, 30, or 60 fps. Choose microphone, system audio, both, or silence. Use **Recover** to salvage an interrupted capture.
- **Automate captures** with `bin\screen.cmd`. The CLI also supports annotations, timed zooms, review bundles, and recovery.

## Views

| Desktop hub | Recording controls |
| --- | --- |
| ![Shutterpane desktop hub](docs/screenshots/shutterpane-hub.png) | ![Shutterpane active recording state](docs/screenshots/shutterpane-recording.png) |

The hub normally stays hidden during capture. The floating bar shows the timer and audio source. Shutterpane asks Windows to exclude the bar from the video.

![Shutterpane floating recording pill](docs/screenshots/shutterpane-hud.png)

## Overlay shortcuts

| Shortcut | Action |
| --- | --- |
| `Print Screen` | Trigger area screenshot overlay (when tray resident is running) |
| `Shift+Print Screen` | Trigger overlay pre-selected to the primary monitor (when tray resident is running) |
| `V` `P` `L` `A` `R` `O` `H` `T` `B` `N` | Switch tool (Select, Pen, Line, Arrow, Rect, Ellipse, Highlight, Text, Redact, Step) |
| `Shift` + drag | Snap Line/Arrow to 45 degrees; constrain Rect/Ellipse to 1:1 |
| `Mouse Wheel` | Resize active text font size or stroke width |
| `Ctrl+A` | Select the full screen |
| `Ctrl+C` | Copy annotated selection to clipboard |
| `Ctrl+S` / `Ctrl+Shift+S` | Save lossless PNG / Save As dialog |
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

Keep the checkout in place after installation. The installed app uses its Python recording engine. Run the installer again if you move the folder.

Shutterpane starts in the notification area when you sign in to Windows. Look under **Show hidden icons** by the clock. Closing the hub leaves Print Screen active. If Explorer is still starting or another app temporarily holds the key, Shutterpane retries registration.

Left-click the tray icon for area capture. Right-click for recording, the hub, or **Exit Shutterpane**. To restart after exiting, open the **Shutterpane** desktop shortcut. The default installation restores the tray listener when you open the hub. You can close the hub immediately.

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

Commands keep the caller's working directory and refuse to overwrite existing outputs. Odd video dimensions are padded by at most one pixel for H.264. Recordings retain working media under `.screen-work/<session>` beside the output. Shutterpane decodes the video and any requested audio before publishing the MP4. See [recovery](docs/RECORDING_RECOVERY.md), [annotations](ANNOTATIONS.md), [review bundles](HANDOFFS.md), and [CLI usage](AI_USAGE.md).

Saved screenshots and recordings share `screen annotate` for crop, text, arrows, highlights, shapes, symbols, and point-focused zoom:

![Full frame before annotations](docs/screenshots/annotation-before.png)

![Annotated frame during point-focused zoom](docs/screenshots/annotation-zoom.png)

## Privacy and local execution

All capture, annotation, clipboard export, audio mixing, and video encoding run locally. The tray process keeps the renderer ready and waits for a capture request. It opens no network listener and uploads nothing. Preferences (`settings.json`) stay in `%LOCALAPPDATA%\Shutterpane`.

## Development

See [verification](VERIFICATION.md) for the live Windows capture check and UI screenshots.

```powershell
cargo test --locked --lib
python -X utf8 -m unittest discover -s tests -v
```

## License

[MIT](LICENSE)
