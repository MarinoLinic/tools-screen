# Crop and annotate saved media

`annotate` exports a new PNG or H.264 MP4 from an existing local file. Screenshots and recordings share text, arrows, highlights, rectangles, circles, symbols, cropping, and point-focused zoom. Video annotations and zoom can be timed. Existing video audio is preserved by default. The command does not start screen capture, open a window, modify the source, or overwrite a destination. It can process screenshots and videos made by other tools too.

```powershell
screen annotate "C:\Captures\source.png" --spec "C:\Captures\notes.json" --output "C:\Captures\review.png" --print-json
screen annotate "C:\Captures\source.webm" --spec "C:\Captures\notes.json" --output "C:\Captures\review.mp4" --print-json
```

Use a JSON file for instructions. `crop` uses source pixels. All annotation coordinates refer to the **cropped result**, before video padding. Omit `crop` to keep the full image. An empty annotations array performs only the crop.

```json
{
  "crop": [100, 80, 800, 500],
  "annotations": [
    {"type": "rectangle", "x": 40, "y": 100, "width": 300, "height": 180, "color": "#ff453a", "stroke": 5},
    {"type": "arrow", "from": [600, 80], "to": [350, 150], "color": "#ff453a", "stroke": 5},
    {"type": "text", "x": 380, "y": 20, "text": "1. Added source", "size": 28, "color": "#ffffff", "background": "#172536ee"},
    {"type": "symbol", "symbol": "check", "x": 680, "y": 300, "width": 60, "height": 60, "color": "#16854b", "stroke": 7},
    {"type": "circle", "x": 40, "y": 330, "width": 80, "height": 80, "color": "#ff453a", "fill": "#ff453a22"}
  ]
}
```

Types are `text`, `arrow`, `highlight`, `rectangle`, `circle` (an ellipse when width differs from height), and `symbol`. A highlight uses rectangle geometry with a yellow outline and translucent yellow fill by default; change `color` or `fill` when needed. Symbols are `check`, `cross`, and `plus`; use text for numbered labels and other characters. Text is literal Unicode in Segoe UI Bold, with default size 28px and padding 6px. `background` is optional. The renderer checks that the entire text box fits. Colors use `#RRGGBB` or `#RRGGBBAA`; `AA` is opacity. Rectangles/circles accept optional `fill`. Stroke defaults to 4px. Annotation order determines which item appears on top.

For video, any item can have `start` and `end` in seconds. It appears at `start` and disappears at `end`; omitted values mean the start/end of the video. Timing is rejected for still images. For example:

```json
{"annotations": [{"type": "text", "x": 20, "y": 20, "text": "Source added", "background": "#172536ee", "color": "#ffffff", "start": 1, "end": 3}]}
```

## Zoom into a chosen point

Use `zoom` alongside `annotations`. The center is in pixels of the cropped image. Output dimensions stay the same, and the view is clamped at the edges so it does not reveal blank space. The camera zoom happens after annotation drawing: arrows, highlights, and labels follow the picture and grow with it. Place labels near the focus if they should stay visible while zoomed.

For a screenshot, use one static focus:

```json
{"zoom": [{"scale": 2, "center": [600, 250]}], "annotations": [{"type": "highlight", "x": 540, "y": 220, "width": 120, "height": 60}]}
```

For a recording, use up to eight nonoverlapping zoom windows. This zooms in from 1.0 to 1.4 seconds, holds at 2x, and zooms out from 3.6 to 4.0 seconds. Its arrow and label appear from 0.8 to 4.2 seconds:

```json
{
  "zoom": [{"scale": 2, "center": [600, 250], "start": 1, "end": 4, "transition": 0.4}],
  "annotations": [
    {"type": "highlight", "x": 540, "y": 220, "width": 120, "height": 60, "start": 0.8, "end": 4.2},
    {"type": "arrow", "from": [420, 320], "to": [540, 255], "start": 0.8, "end": 4.2},
    {"type": "text", "x": 520, "y": 175, "text": "Check this value", "size": 20, "start": 0.8, "end": 4.2}
  ]
}
```

Scale is 1–8. Video `start`/`end` default to the recording's full duration. `transition` is the duration of each smooth zoom ramp, defaulting to 0.3 seconds or half the window if shorter. It cannot exceed half the window. Set it to 0 for an immediate cut. Screenshot zoom rejects timing fields. A point stays fixed during each window; this is camera focus, not automatic tracking of a moving object. Zoomed video uses a constant frame rate matching the source's reported average, restricted to 1–120 fps. Ordinary Screen Tools recordings keep their selected frame rate. Variable-frame-rate footage is resampled for zoom.

## Audio and media limits

Input images: PNG, JPEG, WebP (first frame). Input video: MP4, WebM, MOV, MKV. Output images must be PNG; output videos must be MP4. Video annotations preserve existing audio streams by encoding them as AAC; they never open recording devices or add sound to a silent source. Set the top-level `"audio": "mute"` to intentionally remove audio. `"audio": "preserve"` is the default. This replaces the earlier always-silent annotation export behavior. Audio is not applicable to still images. Video dimensions are padded by at most one pixel for H.264. Rotation metadata must be normalized before annotation; coordinates use encoded pixels. Non-square pixels are normalized to square pixels without resizing.

Limits keep local exports bounded: input at most 64 megapixels; cropped output at most 8192px per side and 16 megapixels; 32 items; video duration at most one hour; and at most eight consecutive timing groups. Tall full-page screenshots can therefore be cropped down without first making another image. Adjacent items with identical timing share a layer; alternating timing windows preserve the specified drawing order and use additional groups. Text is at most 500 characters. No expressions, commands, arbitrary fonts or network URLs are evaluated from the spec.

The tool uses the installed FFmpeg/FFprobe and Windows PowerShell 5.1/System.Drawing. No Python package install is needed. Rendering is hidden and creates no desktop-capture session. JSON stdout follows the existing CLI contract and includes the output media, source path, crop, annotation count and retained log. Render layers, filter graph, normalized spec, failures and partial outputs remain in a unique `.screen-work` folder beside the destination; they are not deleted automatically. Timed-out/interrupted owned renderer/encoder process trees are stopped.

The JSON result also reports normalized `zoom` windows, `zoom_fps` when a video camera is used, and actual `silent` status based on the output streams. Camera expressions use FFmpeg's documented [zoompan filter](https://ffmpeg.org/ffmpeg-filters.html#zoompan); specs accept numeric settings only.
