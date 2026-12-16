# Verification

Run the following checks from the checkout with FFmpeg and FFprobe on PATH.

```powershell
cargo check --locked --all-targets
cargo test --locked --lib
py -3.12 -X utf8 -m unittest discover -s tests -v
```

The Rust tests cover selection geometry, pixel-accurate cropping and compositing, and protection against overwriting screenshots. CI builds the Rust code on Windows, Linux and macOS. Desktop capture requires Windows.

The Windows Python suite uses generated media to exercise file preservation, default audio privacy, recording stop and recovery, Unicode paths, annotations, and review path and HTML safety. Set `SCREEN_TEST_ARTIFACTS` to choose a temporary output directory.

## Live Windows check

1. Open a moving test pattern. Set audio to Off and select a temporary output folder. Press Print Screen, drag a 640 × 360 box across the usual hub position, and use Quick Save. Check the PNG dimensions and edges.
2. Repeat the selection and choose Record. Wait for the red indicator. Click Stop after a few seconds. Check that the hub returns with a playable file.
3. Repeat from the desktop shortcut using Select Area & Record. Inspect the first, middle and last frames for motion, correct framing, and any visible hub or controls. Check the whole file with `ffmpeg -v error -xerror -i clip.mp4 -f null -`.
4. Restore the original folders and audio settings. Check that Escape dismisses the overlay and no test encoder remains running.

For reproducible UI screenshots, run `Shutterpane.exe --render-review hub hub.png`. The other views are `overlay`, `recording` and `hud`. These use sample content. Only the live check exercises the recording pipeline.
