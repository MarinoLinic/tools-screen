# Recording and recovery

Recording first writes a fragmented H.264 working file in `.screen-work/<session>/video.mp4` beside the requested destination. A `capture.json` in that session records the output path, requested audio, and lifecycle state. The recorder owns a file lock until capture stops and finalization finishes. The requested final MP4 is published only after the video and requested audio decode successfully.

The GUI reports elapsed time and written segments during recording. Segment count comes from complete MP4 structure on disk. It becomes a verified playable result only after decoding. Stop moves through finalization, checking, and saving in a background worker. Idle windows stop polling.

## Use retained work

Choose **Recover…** in Screen Tools, select the session's `capture.json`, and choose a new output name. The command line uses the same helper.

```powershell
screen recover "C:\Captures\.screen-work\SESSION" -o "C:\Captures\recovered.mp4" --print-json
```

The operation refuses a session still held by the recorder and refuses an existing output or the original requested destination. It copies complete adjacent `moof` and `mdat` units from the supported fragmented layout, verifies that source prefix, finalizes a candidate, and strictly decodes all its video and audio before publishing. Original files, logs, and incomplete work are retained. The final JSON includes `session`, `recovery`, and `media`. A file saved successfully with a later receipt-write failure is returned with a `warning` naming the saved file.

If audio was requested, its required WAV inputs must be present. The existing capturer writes stereo PCM16 at 48 kHz with a 44-byte WAV header. Recovery repairs those length fields on new copies using the block-aligned bytes that survived. Other WAV layouts fail explicitly. A recovered recording stops at the shortest surviving required audio endpoint so padding cannot conceal missing recorded audio.

## Boundaries

Recovery can fail before the first complete video fragment. It also fails on a corrupt complete fragment, missing requested audio, or an incompatible retained format. It preserves those inputs for another recovery approach. The fragment-prefix method is specific to the documented recorder layout.

Tests use generated video and audio. They cover normal completion, forced encoder termination, a truncated fragment, corrupt interior samples, absent audio, shortened audio, active-session exclusion, Unicode paths, and an output appearing during validation. An application process interruption establishes a different guarantee from a power failure or damaged filesystem.

For a separate interrupted MP4 containing its own audio tracks, use Video Tools `vt verify FILE --require-audio --print-json` and `vt recover FILE -o NEW.mp4 --require-audio --print-json`. Screen Tools uses the capture session because its audio lives in separate WAVs.

## Continue development

The Recorder lives in `screen_tools.py` and the desktop UI lives in `src/`. Session locks, safe receipt writes, prefix scanning, WAV repair, verification, and publication live in `recording_recovery.py`. Optional device capture remains in `recording_audio.py` and `wasapi_capture.cs`.

```powershell
py -3.12 -m unittest discover -s tests -p test_recording_recovery.py -v
py -3.12 -m unittest discover -s tests -p test_recording_flow.py -v
py -3.12 -m unittest discover -s tests -v
```

The generated flow tests patch the input to FFmpeg's local test source. They open no capture or audio devices. The separate own-window GUI check uses the normal Windows window-capture route with audio off.
