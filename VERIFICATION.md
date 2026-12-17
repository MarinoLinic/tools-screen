# Verification

Run the following checks from the checkout with FFmpeg and FFprobe on PATH.

```powershell
cargo check --locked --all-targets
cargo test --locked --lib
py -3.12 -X utf8 -m unittest discover -s tests -v
```

The Rust tests cover selection geometry, pixel-accurate cropping and compositing, text wrapping with whitespace and Unicode, protection against overwriting screenshots, and independence of Noise and Solid exports from the pixels they cover, including overlapping mosaics. CI builds the Rust code on Windows, Linux and macOS. Desktop capture requires Windows.

The Windows Python suite uses generated media to exercise file preservation, default audio privacy, recording stop and recovery, Unicode paths, annotations, and review path and HTML safety. Set `SCREEN_TEST_ARTIFACTS` to choose a temporary output directory.

## Live Windows check

Launch the Startup shortcut and confirm that the tray icon appears with no hub. Open and close the desktop shortcut, then check Print Screen and Escape. Exit from the tray, relaunch the desktop shortcut, and confirm the same keys work after closing the hub. Only one tray process should remain. For latency checks, time the first visibly dimmed pixels and the first visible selection on a bright test surface. The renderer can have a visible window offscreen before it is ready.

1. Open a moving test pattern. Set audio to Off and select a temporary output folder. Press Print Screen, drag a 640 × 360 box across the usual hub position, and press Ctrl+S. Choose a temporary folder. Repeat and check that two distinct PNGs have the correct dimensions and edges. Verify Ctrl+Shift+S opens Save As.
2. Add a label with **T**. Choose Georgia, click outside it, press **V**, then double-click the label and edit it. Check the exported text, face, background, and line breaks.
3. Repeat the selection and choose Record. Wait for the red indicator. Verify that only the outside dims and remains clickable. Click Stop after a few seconds. Check that the shade clears and the hub returns with a playable file. Use a directory with spaces, a comma and accented characters. Check both the saved item's Folder button and Open beside Recordings.
4. Repeat from the desktop shortcut using Select Area & Record. Inspect the first, middle and last frames for motion, correct framing, and any visible hub or controls. Check the whole file with `ffmpeg -v error -xerror -i clip.mp4 -f null -`.
5. Restore the original folders and audio settings. Check that Escape dismisses the overlay and no test encoder remains running.

For reproducible UI screenshots, run `Shutterpane.exe --render-review hub hub.png`. The other views are `overlay`, `text`, `palette`, `highlight`, `redact`, `recording` and `hud`. These use sample content. Only the live check exercises the recording pipeline.
