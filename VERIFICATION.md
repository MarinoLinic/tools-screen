# Verification

## Shutterpane desktop app and recording bridge

- Rust unit tests (`cargo test --locked --lib`) verify selection clamping, move, all eight resize handles, inverted drag normalization, Shift angle/aspect snapping, undo/redo/delete, hit-testing, 1:1 physical-pixel cropping, composite rendering across blur, highlight, pen, arrow, rectangle, ellipse, step badges, and Unicode text, unique non-overwriting paths, and clipboard image round-trips.
- Cross-platform Rust compilation (`cargo check --locked --all-targets` and `cargo test --locked --lib`) targets Windows, Linux, and macOS.
- Windows live verification exercised:
  - `Shutterpane.exe --render-review` inspection of the Desktop Hub (`docs/screenshots/shutterpane-hub.png`), capture & markup overlay (`docs/screenshots/shutterpane-overlay.png`), active recording state (`docs/screenshots/shutterpane-recording.png`), and floating HUD pill (`docs/screenshots/shutterpane-hud.png`).
  - Live `screen screenshot` verification confirming exact `1920x1080` physical pixel dimensions under 125% DPI scaling.
  - Live `record-bridge` 640x360 desktop-region recording stopped cleanly via stdin `"stop\n"`, producing a decoded H.264 MP4 with zero leftover encoder processes.

## Shared CLI, annotations, recovery, and review bundles

- All 61 Python unit tests (`python -X utf8 -m unittest discover -s tests -v`) pass against generated synthetic FFmpeg/System.Drawing fixtures and portable temp directories (`SCREEN_TEST_ARTIFACTS` / system temp):
  - Capture contracts: non-overwrite safety, exact window matching, virtual desktop bounds validation, Unicode media probing, and failed-encoder handling.
  - Recording flow and recovery (`docs/RECORDING_RECOVERY.md`): fragmented H.264 writing, `SessionLock` mutual exclusion, `record-bridge` JSON-line control and EOF shutdown, forced encoder termination recovery, PCM WAV header repair, audio-duration clamping, and full-decode verification.
  - Saved-media annotations (`ANNOTATIONS.md`): crop-relative coordinates, highlights, arrows, text, shapes, symbols, static image zoom, timed video zoom windows, audio preservation, and explicit mute.
  - Review bundles and chat previews (`HANDOFFS.md`): ordered manifests, HTML escaping, path boundary enforcement, and exact payload byte limits.
