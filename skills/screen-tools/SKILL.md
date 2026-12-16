---
name: screen-tools
description: Capture local Windows screenshots and recordings through Shutterpane and the screen CLI, and edit saved screenshots or recordings with highlights, arrows, text, shapes, cropping, and point-focused zoom.
---

# Shutterpane / Screen Tools

Program: `<checkout>`.
Use `bin/screen.cmd` by absolute path if `screen` is absent from PATH. Read `AI_USAGE.md` for commands and result details. Uses Python 3.12, FFmpeg, FFprobe, and the native Shutterpane desktop app (`install-desktop.ps1`).

```powershell
screen doctor --print-json
screen windows --print-json
screen capture
screen screenshot --region 0 0 640 360 --output "C:\Requested Folder\screen.png" --print-json
screen record --duration 10 --fps 15 --output "C:\Requested Folder\demo.mp4" --print-json
screen annotate "C:\Requested Folder\source.png" --spec "C:\Requested Folder\notes.json" --output "C:\Requested Folder\marked.png" --print-json
screen recover SESSION_FOLDER -o NEW.mp4 --print-json
```

Use explicit new output paths; existing files are always refused with no overwrite option.

Use `annotate` for saved screenshots and recordings: crop, text, arrows, translucent highlights, rectangle/circle, check/cross/plus, and point-focused `zoom` (one static `{scale,center:[x,y]}` for an image, or up to eight nonoverlapping timed windows for video). Coordinates refer to the cropped result; drawings move with camera zoom. Video exports preserve AAC audio unless `"audio":"mute"` is set.

For automated recordings always supply a finite `--duration`. Defaults are 30 fps and audio off (`review`: 15 fps, audio off). Announce selected audio or desktop capture before starting. `--region X Y WIDTH HEIGHT` uses physical virtual-desktop pixels. Check `--print-json` (`exit_code`, `status`, `files`, `media`) and inspect actual frames before visual claims.

End every owned capture immediately after inspection or recording before replying, ensuring no FFmpeg or capture session stays open.

Recordings retain fragmented working video and `capture.json` under `.screen-work/<session>` beside the output. Use `screen recover SESSION_FOLDER -o NEW.mp4 --print-json` or the app's Recover button for interrupted sessions. See [docs/RECORDING_RECOVERY.md](docs/RECORDING_RECOVERY.md).

## Project reviews

Use `screen review --project NAME --kind visual|code|research|files --title "..." --summary "..." --print-json` or `--manifest REVIEW.json --print-json` to collect ordered evidence, and `screen chat-preview BUNDLE -o NEW.html --print-json` for byte-limited HTML/WebP/MP4 previews. See `HANDOFFS.md`.
