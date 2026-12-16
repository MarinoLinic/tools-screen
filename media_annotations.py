"""Crop and annotate existing local media without opening a capture session."""
from __future__ import annotations

import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import uuid
from fractions import Fraction


IMAGE_SUFFIXES = {'.png', '.jpg', '.jpeg', '.webp'}
VIDEO_SUFFIXES = {'.mp4', '.webm', '.mov', '.mkv'}
HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def number(value, label, minimum=0, maximum=8192):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        raise ValueError(f'{label} must be a finite number.')
    if not minimum <= value <= maximum:
        raise ValueError(f'{label} must be between {minimum} and {maximum}.')
    return value


def color(value, label):
    if not isinstance(value, str) or not re.fullmatch(r'#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?', value):
        raise ValueError(f'{label} must be #RRGGBB or #RRGGBBAA.')
    return value


def validate_spec(spec, width, height, duration=None):
    """Coordinates refer to the cropped image; timings are video seconds."""
    if not isinstance(spec, dict) or set(spec) - {'crop', 'annotations', 'zoom', 'audio'}:
        raise ValueError('Spec must contain only crop, annotations, zoom and audio.')
    crop = spec.get('crop', [0, 0, width, height])
    if not isinstance(crop, list) or len(crop) != 4 or any(type(n) is not int for n in crop):
        raise ValueError('crop must be [x, y, width, height] in whole pixels.')
    x, y, w, h = crop
    if x < 0 or y < 0 or w <= 0 or h <= 0 or x + w > width or y + h > height:
        raise ValueError('crop must lie within the source dimensions.')
    validate_zoom(spec.get('zoom', []), w, h, duration)
    if 'audio' in spec and (duration is None or spec['audio'] not in ('preserve', 'mute')):
        raise ValueError('audio must be preserve or mute, and is only supported for video.')
    items = spec.get('annotations', [])
    if not isinstance(items, list) or len(items) > 32:
        raise ValueError('annotations must be an array with at most 32 items.')
    groups = []
    for index, item in enumerate(items):
        if not isinstance(item, dict):
            raise ValueError(f'Annotation {index + 1} must be an object.')
        kind = item.get('type')
        fields = {
            'text': {'x', 'y', 'text', 'size', 'background', 'padding'},
            'arrow': {'from', 'to'},
            'rectangle': {'x', 'y', 'width', 'height', 'fill'},
            'highlight': {'x', 'y', 'width', 'height', 'fill'},
            'circle': {'x', 'y', 'width', 'height', 'fill'},
            'symbol': {'x', 'y', 'width', 'height', 'symbol'},
        }
        if not isinstance(kind, str) or kind not in fields or set(item) - (fields[kind] | {'type', 'color', 'stroke', 'start', 'end'}):
            raise ValueError(f'Annotation {index + 1} has an unknown type or field.')
        item = dict(item)
        item['color'] = color(item.get('color', '#ffd60a' if kind == 'highlight' else '#ff453a'), 'color')
        if kind == 'highlight':
            item['type'] = 'rectangle'
            item['fill'] = item.get('fill', item['color'][:7] + '44')
        item['stroke'] = number(item.get('stroke', 4), 'stroke', 1, 32)
        if kind == 'arrow':
            for key in ('from', 'to'):
                point = item.get(key)
                if not isinstance(point, list) or len(point) != 2:
                    raise ValueError(f'{key} must be [x, y].')
                number(point[0], f'{key}.x', 0, w)
                number(point[1], f'{key}.y', 0, h)
            if item['from'] == item['to']:
                raise ValueError('An arrow needs two different points.')
        else:
            number(item.get('x'), 'x', 0, w)
            number(item.get('y'), 'y', 0, h)
            if kind == 'text':
                if not isinstance(item.get('text'), str) or not item['text'].strip() or len(item['text']) > 500:
                    raise ValueError('text must contain 1-500 characters.')
                item['size'] = number(item.get('size', 28), 'size', 8, 160)
                item['padding'] = number(item.get('padding', 6), 'padding', 0, 32)
                if 'background' in item:
                    color(item['background'], 'background')
            else:
                number(item.get('width'), 'width', 1, w)
                number(item.get('height'), 'height', 1, h)
                if item['x'] + item['width'] > w or item['y'] + item['height'] > h:
                    raise ValueError('Annotation bounds must lie within the cropped image.')
                if 'fill' in item:
                    color(item['fill'], 'fill')
                if kind == 'symbol' and (not isinstance(item.get('symbol'), str) or item['symbol'] not in {'check', 'cross', 'plus'}):
                    raise ValueError('symbol must be check, cross or plus.')
        if duration is None:
            if 'start' in item or 'end' in item:
                raise ValueError('start/end timing is only supported for video.')
            timing = (None, None)
        else:
            start = number(item.get('start', 0), 'start', 0, duration)
            end = number(item.get('end', duration), 'end', 0, duration)
            if end <= start:
                raise ValueError('end must be after start.')
            timing = (start, end)
        # Only merge adjacent equal windows; non-adjacent merges would change z-order.
        if not groups or groups[-1][0] != timing:
            groups.append((timing, []))
        groups[-1][1].append(item)
    if len(groups) > 8:
        raise ValueError('Use at most 8 consecutive annotation timing groups per export.')
    return crop, groups


def validate_zoom(items, width, height, duration=None):
    """One static still-image focus or up to eight nonoverlapping video windows."""
    if not isinstance(items, list) or len(items) > (1 if duration is None else 8):
        raise ValueError('zoom must be an array: at most one focus for images or eight for video.')
    result = []
    for item in items:
        fields = {'scale', 'center'} | ({'start', 'end', 'transition'} if duration is not None else set())
        if not isinstance(item, dict) or set(item) - fields:
            raise ValueError('Zoom focus has an unknown field or image-only timing.')
        scale = number(item.get('scale'), 'zoom.scale', 1, 8)
        point = item.get('center')
        if not isinstance(point, list) or len(point) != 2:
            raise ValueError('zoom.center must be [x, y] in cropped-image pixels.')
        number(point[0], 'zoom.center.x', 0, width)
        number(point[1], 'zoom.center.y', 0, height)
        focus = {'scale': scale, 'center': point}
        if duration is not None:
            start = number(item.get('start', 0), 'zoom.start', 0, duration)
            end = number(item.get('end', duration), 'zoom.end', 0, duration)
            if end <= start:
                raise ValueError('Zoom end must be after start.')
            transition = number(item.get('transition', min(0.3, (end-start)/2)),
                                'zoom.transition', 0, (end-start)/2)
            focus.update(start=start, end=end, transition=transition)
        result.append(focus)
    result.sort(key=lambda f: f.get('start', 0))
    if any(b['start'] < a['end'] for a, b in zip(result, result[1:])):
        raise ValueError('Zoom windows must not overlap.')
    return result


def zoom_filter(focuses, width, height, fps=None):
    if fps is None:
        focus = focuses[0]
        w, h = max(1, round(width/focus['scale'])), max(1, round(height/focus['scale']))
        x = min(width-w, max(0, round(focus['center'][0]-w/2)))
        y = min(height-h, max(0, round(focus['center'][1]-h/2)))
        return f'crop={w}:{h}:{x}:{y}:exact=1,scale={width}:{height}:flags=lanczos'
    terms = []
    cx, cy = str(width/2), str(height/2)
    for focus in reversed(focuses):
        start, end, ramp = focus['start'], focus['end'], focus['transition']
        active = f'gte(it,{start})*lt(it,{end})'
        if ramp:
            phase = f'max(0,min(1,min((it-{start})/{ramp},({end}-it)/{ramp})))'
            weight = f'({phase})*({phase})*(3-2*({phase}))'
        else:
            weight = active
        terms.append(f"({focus['scale']-1})*({weight})")
        cx = f"if({active},{focus['center'][0]},{cx})"
        cy = f"if({active},{focus['center'][1]},{cy})"
    zoom = '1+' + '+'.join(terms)
    # Clamp the focus to the edges instead of revealing blank pixels.
    x = f'max(0,min(iw-iw/zoom,({cx})-iw/zoom/2))'
    y = f'max(0,min(ih-ih/zoom,({cy})-ih/zoom/2))'
    return (f"setpts=PTS-STARTPTS,fps={fps},zoompan=z='{zoom}':x='{x}':y='{y}':"
            f'd=1:s={width}x{height}:fps={fps}')


def run_bounded(command, timeout, log, *, stdout=subprocess.DEVNULL, cwd=None, env=None):
    """Stop the owned tree too when FFmpeg is reached through a Windows shim."""
    with subprocess.Popen(command, stdout=stdout, stderr=log, cwd=cwd,
                          env=env, creationflags=HIDDEN) as process:
        try:
            return process.wait(timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            if os.name == 'nt':
                subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'],
                               stdout=subprocess.DEVNULL, stderr=log, timeout=10, creationflags=HIDDEN)
            else:
                process.kill()
            process.wait(timeout=10)
            raise


def annotate_media(input_path, output_path, spec_path, *, probe, ffmpeg):
    source = Path(input_path).expanduser().resolve()
    output = Path(output_path).expanduser().resolve()
    spec_file = Path(spec_path).expanduser().resolve()
    if output.exists():
        raise FileExistsError(f'Refusing to overwrite: {output}')
    if not source.is_file() or source.suffix.lower() not in IMAGE_SUFFIXES | VIDEO_SUFFIXES:
        raise ValueError('Input must be an existing PNG/JPEG/WebP or MP4/WebM/MOV/MKV file.')
    image = source.suffix.lower() in IMAGE_SUFFIXES
    if output.suffix.lower() != ('.png' if image else '.mp4'):
        raise ValueError('Annotated images require .png output; videos require .mp4 output.')
    if not spec_file.is_file() or spec_file.stat().st_size > 1024 * 1024:
        raise ValueError('Spec must be an existing JSON file smaller than 1 MiB.')
    info = probe(source)
    stream = next(s for s in info['streams'] if s.get('codec_type') == 'video')
    width, height = int(stream['width']), int(stream['height'])
    if min(width, height) < 1 or width * height > 64000000:
        raise ValueError('Input exceeds the 64-megapixel decoding limit.')
    rotation = [d.get('rotation', 0) for d in stream.get('side_data_list', [])]
    rotation.append(stream.get('tags', {}).get('rotate', 0))
    if any(float(r) % 360 for r in rotation):
        raise ValueError('Normalize video rotation before annotating; coordinates use encoded pixels.')
    duration = None
    if not image:
        duration = float(info.get('format', {}).get('duration', stream.get('duration', 'nan')))
        number(duration, 'Video duration', 0.001, 3600)
    try:
        spec = json.loads(spec_file.read_text(encoding='utf-8-sig'))
    except (UnicodeError, json.JSONDecodeError) as exc:
        raise ValueError(f'Invalid annotation JSON: {exc}') from exc
    crop, groups = validate_spec(spec, width, height, duration)
    focuses = validate_zoom(spec.get('zoom', []), crop[2], crop[3], duration)
    fps = None
    if focuses and not image:
        try:
            fps = Fraction(stream.get('avg_frame_rate') or stream.get('r_frame_rate', '0/1'))
            number(float(fps), 'Zoom video frame rate', 1, 120)
        except (ValueError, ZeroDivisionError) as exc:
            raise ValueError('Zoom requires a valid source frame rate between 1 and 120 fps.') from exc
    preserve_audio = not image and spec.get('audio', 'preserve') == 'preserve'
    if max(crop[2:]) > 8192 or crop[2] * crop[3] > 16777216:
        raise ValueError('Cropped output exceeds 8192px per side or 16 megapixels; choose a smaller crop.')
    powershell = shutil.which('powershell.exe')
    if groups and (os.name != 'nt' or not powershell):
        raise RuntimeError('Annotation drawing requires Windows PowerShell and System.Drawing.')
    output.parent.mkdir(parents=True, exist_ok=True)
    work = output.parent / '.screen-work' / uuid.uuid4().hex
    work.mkdir(parents=True)
    payload = {'width': crop[2], 'height': crop[3], 'layers': [
        {'filename': f'layer-{i}.png', 'annotations': items}
        for i, (_, items) in enumerate(groups)]}
    render_spec = work / 'annotations.json'
    render_spec.write_text(json.dumps(payload, ensure_ascii=False), encoding='utf-8')
    log_path = work / 'annotate.log'
    with log_path.open('wb') as log:
        if groups:
            command = [powershell, '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
                       '-File', str(Path(__file__).with_name('render_annotations.ps1')),
                       '-SpecPath', str(render_spec), '-OutputDirectory', str(work)]
            if run_bounded(command, 45, log):
                raise RuntimeError(f'Could not draw annotations. See {log_path}')
        command = [ffmpeg, '-hide_banner', '-loglevel', 'error', '-nostdin', '-n',
                   '-noautorotate', '-i', str(source)]
        for i in range(len(groups)):
            command += ['-i', str(work / f'layer-{i}.png')]
        x, y, w, h = crop
        filters = [f'[0:v:0]crop={w}:{h}:{x}:{y}:exact=1,setsar=1,format=rgba[base]']
        previous = 'base'
        for i, ((start, end), _) in enumerate(groups):
            enabled = '' if image else f":enable='gte(t,{start})*lt(t,{end})'"
            filters.append(f'[{previous}][{i+1}:v:0]overlay=0:0:format=auto:eof_action=repeat{enabled}[layer{i}]')
            previous = f'layer{i}'
        if focuses:
            filters.append(f'[{previous}]{zoom_filter(focuses, w, h, fps)}[focused]')
            previous = 'focused'
        if not image:
            filters.append(f'[{previous}]pad=ceil(iw/2)*2:ceil(ih/2)*2[video]')
            previous = 'video'
        graph = work / 'filters.txt'
        graph.write_text(';\n'.join(filters), encoding='utf-8')
        command += ['-filter_complex_script', str(graph), '-map', f'[{previous}]', '-map_metadata', '-1']
        if preserve_audio:
            command += ['-map', '0:a?', '-c:a', 'aac', '-b:a', '192k']
        else:
            command += ['-an']
        if image:
            command += ['-frames:v', '1', '-update', '1']
        else:
            command += ['-t', str(duration), '-c:v', 'libx264', '-preset', 'veryfast',
                        '-crf', '20', '-pix_fmt', 'yuv420p', '-movflags', '+faststart']
        command.append(str(output))
        if run_bounded(command, max(60, min(3600, (duration or 1) * 4)), log):
            raise RuntimeError(f'Annotation export failed. Partial output and log are retained: {log_path}')
    media = probe(output)
    return {'media': media, 'log': str(log_path), 'source': str(source),
            'crop': crop, 'annotation_count': len(spec.get('annotations', [])),
            'zoom': focuses, 'zoom_fps': str(fps) if fps is not None else None,
            'silent': not any(s.get('codec_type') == 'audio' for s in media['streams'])}
