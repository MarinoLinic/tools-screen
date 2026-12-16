# Project review bundles

Review artifacts live in one place:

```text
<review-root>/
  project-name/
    20261108T175500-a1b2c3d4/
      index.html        readable review with a video player
      review.md         portable explanation and evidence links
      review.json       structured result and actual media metadata
      walkthrough.mp4   or a copied browser recording
      image-02.png      optional screenshot
      artifact-03.md    optional copied evidence
```

The project directory and each timestamped folder can be cleared through the normal Windows Recycle Bin whenever wanted. There is no automatic expiry, deletion, upload or background service. Original project files are preserved. `SCREEN_REVIEW_ROOT` or `--root` can select another review location.

## Record a native application

Announce desktop capture, keep the target visible, and run:

```powershell
screen review --project my-app --kind visual --title "Filter behavior" --summary "The list now retains the selected filter after navigation." --record-seconds 15 --region 0 0 1000 700 --change "Kept filter state on back navigation." --check "Focused navigation regression passed." --project-path "C:\Projects\my-app" --print-json
```

The command records silently by default through the shared Screen Tools recorder (15 fps). Choose `--fps 15|24|30|60` and, when warranted, `--audio microphone|system|both`; announce selected audio capture first. See README/AI_USAGE for default-device and retained-intermediate details. A longer running command can be left in its owned tool session while the agent performs the walkthrough; wait for it to finish before packaging or delivery. `--source window --window-title "Exact title"` is available, with the usual GDI limitations. The same frame rates and physical pixel regions apply as for `screen record`. Review recording duration must be finite, positive and at most 120 seconds. Video metadata is checked with FFprobe. The recording still needs visual review by the agent.

## Import a browser recording

```powershell
screen review --project my-app --kind visual --title "Updated gallery" --summary "Coin images flip on hover and open in a two-sided viewer." --video "C:\Capture Work\walkthrough.webm" --preview-url "http://127.0.0.1:4321/gallery" --check "Desktop and 390px interactions checked." --print-json
```

Importing accepts a valid MP4 or WebM, copies it and preserves the original. Repeat `--image PATH` for PNG/JPEG/WebP screenshots or `--artifact PATH` for relevant reports. Attachments receive safe unique filenames. Choose proportionate evidence: inspected screenshots can fully cover static changes or notices; use video when motion or a sequence helps review. Show a blocking error or stuck screen promptly during work rather than waiting for the final bundle. The CLI's `--kind visual` recording validator still requires video or its explicit fallback flag; screenshot-only research/code/file reviews can use their matching kind, and screenshots may also be shown directly without a bundle. Do not invent a recording failure or a preview URL merely to satisfy a validator.

## Order evidence and pair comparisons

Save a version 1 review manifest and run:

```powershell
screen review --manifest review-input.json --print-json
```

```json
{
  "version": 1,
  "project": "inventory",
  "title": "Inventory review",
  "summary": "Check the revised chart and motion near the transition.",
  "items": [
    {"kind": "image", "label": "Chart layout", "before": "old/chart.png", "after": "new/chart.png"},
    {"kind": "artifact", "label": "Verification notes", "path": "notes.md"},
    {"kind": "video", "label": "Transition", "before": "old/clip.mp4", "after": "new/clip.mp4",
     "at": [0.25, 1.5], "range": [0, 3]},
    {"kind": "image", "label": "Detail view", "path": "new/detail.png"}
  ]
}
```

Paths are absolute or relative to the manifest. Each item takes one `path`, or both `before` and `after` for the same media type. The report preserves labels and the array order. It links to each original file on this PC and keeps only generated previews inside the bundle. Moving an original can break its link. Use `"preview": false` for link-only media. Optional top-level fields are `kind` (defaults to `visual`), `changes`, `checks`, and `limitations`. The latter three accept arrays of strings.

Up to 200 entries can be listed. Photo Tools renders up to 12 images, counting both sides of each still pair. Single images appear in a numbered overview and paired stills remain side by side. Video Tools renders previews for up to four video entries. Use `at` for one to four sample times in seconds (default `[0]`) and an optional `range` for a motion excerpt up to 12 seconds. Times must fit the shorter clip for a comparison. Items beyond a preview limit remain linked. Only the matching tool is required for each kind of generated preview. Open **index.html** locally to see images and play the clips. Use **review.json** to map the evidence and previews to original paths.

## Keep chat previews within a byte budget

After saving a review, prepare just the evidence you want to share:

```powershell
screen chat-preview REVIEW_DIR -o comparison.html --item 2 --print-json
screen chat-preview REVIEW_DIR -o still.webp --max-bytes 60000 --print-json
screen chat-preview REVIEW_DIR -o excerpt.mp4 --start 4 --duration 3 --max-bytes 160000 --print-json
screen chat-preview REVIEW_DIR -o excerpt.html --kind video --start 4 --duration 3 --print-json
```

Use the saved review folder or its `review.json`. The output is one new file in an existing folder. An HTML file embeds one WebP or MP4 and includes a link to the full local review. Use `--item N` to choose an ordered item or a numbered attachment in a standard review. The default still uses the contact-sheet overview when present, then the first available still, then a frame from a saved video. A video preview starts at zero by default and lasts up to five seconds. Choose a different start and a duration up to 12 seconds when useful. Video previews keep a source audio track when present.

The default cap is **256 KiB (262,144 bytes)**. `payload_bytes` is the exact size of the file to share, including markup and base64 for HTML. `media_bytes` is the image or clip size before wrapping. Check these fields, inspect the preview, and share the full review link alongside it. For chat hosts that block local file links inside HTML, send the `review` path as a normal clickable link. Use the measured HTML file as-is through the host's HTML preview and render tools. Adding further media changes the payload.

When suitable media is unavailable or cannot fit, `status: "link_only"` returns the review path and writes no attachment. The local review and its evidence remain available at their original paths.

## Research, backend or file changes

```powershell
screen review --project source-review --kind research --title "Source recovery" --summary "Recovered the available originals and recorded the remaining gaps." --change "Added provenance for retained files." --check "Originals passed format and hash checks." --limitation "Content review remains pending." --artifact "C:\Research\source-ledger.md" --print-json
screen reviews --project source-review --print-json
```

Use `--kind code` for nonvisual code work and `--kind files` for organization/export work. Repeat `--change`, `--check` and `--limitation` as needed. The summary must describe the actual result. Test-count claims, content claims and source status are supplied by the author, not inferred by the tool. Keep acquired evidence, completed analysis and future plans distinct. A selective folder tree can be supplied as a text artifact when it helps explain a move; copying an entire repository is unnecessary.

## Show the result

Cover every distinct changed page type and major component with representative inspected evidence: a homepage does not show an article, transcript, editor or settings redesign. Do not capture every repeated article. Show relevant views in chat during development and at handoff, including phone/desktop differences where material.

For website work, leave one verified local application preview available, with automatic shutdown after about two hours of meaningful inactivity. Reuse an existing suitable server and track the owned process. Health polling and HMR heartbeats must not keep it alive indefinitely. If only a finite two-hour lifetime is practical, disclose that distinction. The review CLI does not start or supervise the application server; its project launcher or an owned watchdog must implement the timeout. Include the URL, timeout and exact stop/reopen command. A review HTML file is separate from the actual application preview.

Inspect the media and generated report before delivery. For inline HTML use embedded data URLs when local paths are not reachable. Rendering a report does not turn its preview link into a running server. A local `127.0.0.1` link needs its project server to remain running.

The final summary should make the current result easy to judge: the demonstration or concrete evidence, what changed, what was checked, any material limitation, and where the review bundle lives. Durable source and project documentation remain in their repositories.
