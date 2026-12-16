"""Prepare one byte-limited chat attachment from a saved review."""

import base64
from html import escape
import json
import math
import os
from pathlib import Path
from tempfile import TemporaryDirectory

from media_annotations import run_bounded


DEFAULT_MAX_BYTES = 256 * 1024
FORMATS = {'.html': 'html', '.webp': 'image', '.mp4': 'video'}
IMAGE_SETTINGS = ((1200, 84), (1000, 77), (800, 70), (640, 64), (480, 58), (320, 52))


def _candidates(data, item):
    overview = data.get('overview')
    if 'items' in data:
        items = data['items']
        if item is not None:
            items = [entry for entry in items if entry['id'] == item]
            if not items:
                raise ValueError(f'There is no review item {item}.')
        if overview and (item is None or item in overview['ids']):
            yield 'image', overview['name'], 'Still overview', None
        for entry in items:
            for preview in entry['previews']:
                yield preview['kind'], preview['name'], entry['label'], preview.get('caption_centers')
    else:
        attachments = data['attachments']
        if item is not None:
            if not 1 <= item <= len(attachments):
                raise ValueError(f'There is no review attachment {item}.')
            attachments = [attachments[item - 1]]
        for entry in attachments:
            if entry['kind'] in ('image', 'video'):
                yield entry['kind'], entry['name'], entry['label'], None


def _source(bundle, data, kind, item):
    candidates = []
    for candidate_kind, name, label, centers in _candidates(data, item):
        path = (bundle / name).resolve()
        if not path.is_relative_to(bundle):
            raise ValueError('A saved preview path points outside its review folder.')
        if path.is_file():
            candidates.append((candidate_kind, path, label, centers))
    for candidate_kind in ('image', 'video') if kind == 'image' else ('video',):
        for candidate in candidates:
            if candidate[0] == candidate_kind:
                return candidate
    return None


def _html(content, kind, label, review, centers=None):
    captions = ''
    if kind == 'image' and isinstance(centers, list) and len(centers) == 2 and all(
        type(center) in (float, int) and 0 <= center <= 100 for center in centers
    ):
        captions = ('<div class="pair">'
                    + ''.join(f'<span style="--center:{center}%">{name}</span>'
                              for center, name in zip(centers, ('Before', 'After')))
                    + '</div>')
        label_alt = f'{label}. Before on the left. After on the right.'
    else:
        label_alt = label
    encoded = base64.b64encode(content)
    if kind == 'image':
        start = f'<img alt="{escape(label_alt, quote=True)}" src="data:image/webp;base64,'
    else:
        start = f'<video controls playsinline preload="metadata" aria-label="{escape(label, quote=True)}" src="data:video/mp4;base64,'
    end = '"></video>' if kind == 'video' else '">'
    head = '''<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>Review preview</title>
<style>
:root{color-scheme:light dark;font:14px/1.5 var(--font-sans,system-ui,sans-serif);color:var(--foreground,CanvasText)}
figure{margin:0}img,video{display:block;width:100%;height:auto;max-height:830px;object-fit:contain;border-radius:var(--radius,8px)}
figcaption{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:center;gap:0 12px;padding-top:5px;color:var(--muted-foreground,CanvasText)}
figcaption span{overflow-wrap:anywhere}figcaption a{color:var(--foreground,CanvasText);font-weight:550;display:inline-flex;align-items:center;min-height:44px;text-underline-offset:3px}
.pair{position:relative;min-height:1.75em;color:var(--muted-foreground,CanvasText)}
.pair span{position:absolute;left:clamp(24px,var(--center),calc(100% - 24px));transform:translateX(-50%)}
</style></head><body><figure>'''
    tail = (f'<figcaption><span>{escape(label)}</span>'
            f'<a href="{escape(review.as_uri(), quote=True)}">Open full local review</a></figcaption></figure></body></html>\n')
    return (head + captions + start).encode('utf-8') + encoded + (end + tail).encode('utf-8')


def _encode(command, target, log):
    with log.open('wb') as errors:
        code = run_bounded(command + ['-n', str(target)], 45, errors)
    if code or not target.is_file() or not target.stat().st_size:
        message = log.read_text(encoding='utf-8', errors='replace').strip()
        raise RuntimeError(message or 'FFmpeg did not create a valid chat preview.')
    return target.stat().st_size


def _still(command, stage, source, stream, limit):
    edge = max(stream['width'], stream['height'])
    if source.suffix.lower() == '.webp' and edge <= IMAGE_SETTINGS[0][0] and source.stat().st_size <= limit:
        return source
    for index, (size, quality) in enumerate(IMAGE_SETTINGS):
        size = min(size, edge)
        target = stage / f'still-{index}.webp'
        args = ['-map', '0:v:0', '-an', '-frames:v', '1', '-vf', f'scale={size}:{size}:force_original_aspect_ratio=decrease:flags=lanczos',
                '-c:v', 'libwebp', '-quality', str(quality), '-compression_level', '5']
        if _encode(command + args, target, stage / 'ffmpeg.log') <= limit:
            return target
    return None


def _seconds(media):
    try:
        value = float(media.get('format', {}).get('duration'))
    except (ValueError, TypeError) as error:
        raise ValueError('The selected video has no measurable duration.') from error
    if not math.isfinite(value) or value <= 0:
        raise ValueError('The selected video has no measurable duration.')
    return value


def _clip(command, stage, stream, seconds, channels, limit):
    audio_rate = 48_000 if channels == 2 else 32_000 if channels == 1 else 0
    bitrate = min(900_000, int((min(limit, 2_000_000) - 8192) * 8 / seconds) - audio_rate)
    for index, edge in enumerate((720, 540, 360)):
        if bitrate < 42_000:
            return None
        edge = max(2, min(edge, max(stream['width'], stream['height'])))
        target = stage / f'clip-{index}.mp4'
        args = ['-t', f'{seconds:.6f}', '-map', '0:v:0', '-vf',
                f'scale={edge}:{edge}:force_original_aspect_ratio=decrease:force_divisible_by=2,fps=15',
                '-c:v', 'libx264', '-preset', 'fast', '-pix_fmt', 'yuv420p', '-threads', '2',
                '-b:v', str(bitrate), '-maxrate', str(bitrate), '-bufsize', str(bitrate),
                '-movflags', '+faststart']
        if channels:
            args += ['-map', '0:a:0', '-c:a', 'aac', '-b:a', str(audio_rate), '-ac', str(channels)]
        length = _encode(command + args, target, stage / 'ffmpeg.log')
        if length <= limit:
            return target
        bitrate = int(bitrate * min(0.82, 0.9 * limit / length))
    return None


def create_chat_preview(args, *, ffmpeg, probe):
    bundle = Path(args.bundle).expanduser().resolve(strict=True)
    if bundle.name.lower() == 'review.json':
        bundle = bundle.parent
    review = bundle / 'index.html'
    data = json.loads((bundle / 'review.json').read_text(encoding='utf-8'))
    if not isinstance(data, dict) or data.get('version') != 1 or data.get('status') != 'saved' or not review.is_file():
        raise ValueError('Choose a completed Screen Tools review folder.')
    requested = Path(args.output).expanduser()
    output = requested.parent.resolve(strict=True) / requested.name
    if output.exists() or output.is_symlink():
        raise FileExistsError(f'Refusing to overwrite: {output}')
    form = FORMATS.get(output.suffix.lower())
    if form is None:
        raise ValueError('Use a .html, .webp, or .mp4 output.')
    kind = args.kind or ('video' if form == 'video' else 'image')
    if form not in ('html', kind):
        raise ValueError('Use .webp for an image and .mp4 for a video, or use .html with either kind.')
    if args.max_bytes <= 0:
        raise ValueError('--max-bytes must be positive.')
    if args.item is not None and args.item < 1:
        raise ValueError('--item starts at 1.')
    if not math.isfinite(args.start) or args.start < 0 or not math.isfinite(args.duration) or not 0 < args.duration <= 12:
        raise ValueError('Choose a nonnegative start and a duration between 0 and 12 seconds.')
    if kind != 'video' and (args.start or args.duration != 5):
        raise ValueError('--start and --duration apply to video previews.')

    receipt = {'review': str(review), 'max_bytes': args.max_bytes, 'kind': kind, 'format': output.suffix[1:].lower()}
    try:
        selected = _source(bundle, data, kind, args.item)
    except (KeyError, TypeError) as error:
        raise ValueError('The saved review has an invalid media list.') from error
    if selected is None:
        return {'status': 'link_only', 'payload_bytes': 0, 'reason': 'No saved media for this preview.', **receipt}
    _, source, label, centers = selected
    receipt.update(source=str(source), source_bytes=source.stat().st_size, label=label)
    limit = args.max_bytes
    if form == 'html':
        overhead = len(_html(b'', kind, label, review, centers))
        limit = ((limit - overhead) // 4) * 3

    if limit <= 0:
        return {'status': 'link_only', 'payload_bytes': 0, 'reason': 'The byte budget is too small for this preview.', **receipt}
    media = probe(source)
    stream = next(stream for stream in media['streams'] if stream['codec_type'] == 'video')
    audio = next((stream for stream in media['streams'] if stream['codec_type'] == 'audio'), None)
    channels = min(audio.get('channels', 1), 2) if audio else 0
    command = [ffmpeg, '-hide_banner', '-loglevel', 'error', '-nostdin', '-filter_threads', '2']
    if args.start:
        command += ['-ss', f'{args.start:.6f}']
    command += ['-i', str(source), '-map_metadata', '-1', '-map_chapters', '-1', '-sn', '-dn']
    with TemporaryDirectory(prefix='.screen-chat-', dir=output.parent) as temp:
        stage = Path(temp)
        if kind == 'video':
            seconds = min(args.duration, _seconds(media) - args.start)
            if seconds < 1 / 15:
                raise ValueError('The requested start leaves less than one frame of video.')
            chosen = _clip(command, stage, stream, seconds, channels, limit)
        else:
            chosen = _still(command, stage, source, stream, limit)
        if chosen is None:
            return {'status': 'link_only', 'payload_bytes': 0, 'reason': 'The preview could not fit the byte budget.', **receipt}

        measured = probe(chosen) if chosen != source else media
        video = next(stream for stream in measured['streams'] if stream['codec_type'] == 'video')
        receipt.update(width=video['width'], height=video['height'])
        if kind == 'video':
            encoded_audio = any(stream['codec_type'] == 'audio' for stream in measured['streams'])
            if bool(audio) != encoded_audio:
                raise RuntimeError('The preview did not preserve the source audio track.')
            receipt.update(start=args.start, duration=_seconds(measured), audio=encoded_audio)
        binary = chosen.read_bytes()
        payload = _html(binary, kind, label, review, centers) if form == 'html' else binary
        if len(payload) > args.max_bytes:
            return {'status': 'link_only', 'payload_bytes': 0, 'reason': 'The preview could not fit the byte budget.', **receipt}
        staged = stage / 'attachment'
        staged.write_bytes(payload)
        if os.name == 'nt':
            staged.rename(output)
        else:
            os.link(staged, output)
    return {'status': 'saved', 'files': [str(output)], 'payload_bytes': len(payload),
            'media_bytes': len(binary), **receipt}
