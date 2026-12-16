# Shutterpane and Screen Tools maintenance

- Keep the desktop app (`src/`) and the CLI (`screen_tools.py`) on one shared recording and recovery implementation (`Recorder`, `AudioCapture`, `SessionLock`, `finalize_session`) via `record-bridge` and `recover`. Do not duplicate FFmpeg or WASAPI pipelines in Rust.
- No startup registration, global hotkey hijacking, remote listener, telemetry, or automatic upload. Audio defaults off; optional microphone/system/both uses the owned WASAPI helper. Record defaults to 30 fps and review defaults to 15 fps. Never silently fall back to silence on requested-audio failure. Release audio on every encoder exit/error; retain intermediate WAV/video files with logs.
- Preserve recordings, partial files, and logs. Existing outputs must fail; never silently overwrite or delete user media. Build targets (`target/`), work folders, logs, and captures remain ignored.
- FFmpeg launches without shell strings. Graceful stop sends `q` (or `"stop\n"` over the bridge stdin) and waits; fallback terminates only the owned process tree. Keep stderr in a log to avoid filling an undrained pipe.
- Capture coordinates use physical pixels with DPI awareness (`SetProcessDpiAwarenessContext` per-monitor v2). Primary desktop is bounded explicitly; region capture validates virtual desktop bounds. Video pads odd dimensions for H.264. Validate metadata with FFprobe and strictly decode completed video and all requested audio before publication.
- AI CLI commands require JSON stdout (`--print-json`), stderr progress, explicit output, and a finite recording duration. Keep caller `cwd`.
- End and release every owned capture immediately after use before handoff or exit. Never leave a Windows capture border behind.
- Run `cargo test --locked --lib`, `py -3.12 -m unittest discover -s tests -v`, and a bounded check before releasing changes.
- Saved screenshots and recordings share one `screen annotate` renderer (`media_annotations.py`, `render_annotations.ps1`) and the same marks/camera capabilities; the interactive capture overlay exports lossless 1:1 RGBA crops directly through `resvg`/`tiny-skia`.
