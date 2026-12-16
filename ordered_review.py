"""Build compact review assets from a manifest of existing local files."""

import json
import math
import os
from pathlib import Path
from tempfile import TemporaryFile

from media_annotations import run_bounded


IMAGE_SUFFIXES = {'.png', '.jpg', '.jpeg', '.webp', '.tiff', '.tif'}
VIDEO_SUFFIXES = {'.mp4', '.webm', '.mov', '.mkv'}
PREVIEW_LIMITS = {'image': 12, 'video': 4}


def load_manifest(value):
    manifest = Path(value).expanduser().resolve()
    data = json.loads(manifest.read_text(encoding='utf-8-sig'))
    if not isinstance(data, dict) or type(data.get('version')) is not int or data['version'] != 1:
        raise ValueError('Use a version 1 review manifest.')
    keys = {'version', 'project', 'kind', 'title', 'summary', 'items', 'changes', 'checks', 'limitations'}
    if unknown := data.keys() - keys:
        raise ValueError(f'Unknown review fields: {", ".join(sorted(unknown))}.')
    for key in ('project', 'title', 'summary'):
        if not isinstance(data.get(key), str) or not data[key].strip():
            raise ValueError(f'Give the review a {key}.')
    data.setdefault('kind', 'visual')
    if data['kind'] not in ('visual', 'research', 'code', 'files'):
        raise ValueError('Review kind must be visual, research, code or files.')
    for key in ('changes', 'checks', 'limitations'):
        data.setdefault(key, [])
        if not isinstance(data[key], list) or not all(isinstance(item, str) and item.strip() for item in data[key]):
            raise ValueError(f'Review {key} must be a list of non-empty strings.')
    items = data.get('items')
    if not isinstance(items, list) or not 1 <= len(items) <= 200:
        raise ValueError('List 1 to 200 ordered review items.')
    data['items'] = [_entry(item, index, manifest.parent) for index, item in enumerate(items, 1)]
    return data


def _entry(item, index, folder):
    where = f'Review item {index}'
    keys = {'kind', 'label', 'path', 'before', 'after', 'preview', 'at', 'range'}
    if not isinstance(item, dict) or item.keys() - keys:
        raise ValueError(f'{where} has an unrecognized field or format.')
    kind, label = item.get('kind'), item.get('label')
    if kind not in ('image', 'video', 'artifact') or not isinstance(label, str) or not label.strip():
        raise ValueError(f'{where} needs a label and an image, video or artifact kind.')
    paired = 'before' in item or 'after' in item
    fields = ('before', 'after') if paired else ('path',)
    if paired and (kind == 'artifact' or 'path' in item):
        raise ValueError(f'{where} needs either path or before and after for the same media kind.')
    preview = item.get('preview', kind != 'artifact')
    if type(preview) is not bool or (kind == 'artifact' and preview):
        raise ValueError(f'{where} has an invalid preview setting.')
    result = {'id': index, 'kind': kind, 'label': label.strip(), 'sources': [], 'previews': []}
    for key in fields:
        value = item.get(key)
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f'{where} needs a {key} file path.')
        path = (folder / Path(value).expanduser()).resolve(strict=True)
        extensions = {'image': IMAGE_SUFFIXES, 'video': VIDEO_SUFFIXES}.get(kind)
        if not path.is_file() or (extensions is not None and path.suffix.lower() not in extensions):
            raise ValueError(f'{where} expected a {kind} file at {path}.')
        result['sources'].append({'role': key, 'path': str(path), 'uri': path.as_uri()})
    if kind == 'video' and preview:
        at = item.get('at', [0])
        segment = item.get('range')
        if not isinstance(at, list) or not 1 <= len(at) <= 4 or not all(_time(value) for value in at):
            raise ValueError(f'{where} needs 1 to 4 finite sample times in seconds.')
        if segment is not None and (
            not isinstance(segment, list) or len(segment) != 2 or not all(_time(value) for value in segment)
            or not 0 < segment[1] - segment[0] <= 12
        ):
            raise ValueError(f'{where} needs a motion range of 12 seconds or less.')
        result.update(at=at, range=segment)
    elif 'at' in item or 'range' in item:
        raise ValueError(f'{where} can only use at or range on a video with previews enabled.')
    result['preview_requested'] = preview
    return result


def _time(value):
    return type(value) in (int, float) and 0 <= value <= 86400 and math.isfinite(value)


def run_tool(name, arguments):
    parent = Path(__file__).resolve().parent.parent
    project = parent / f'tools-{name}'
    environment = Path.home() / '.local-tools' / 'tools-photo' / '.venv' if name == 'photo' else project / '.venv'
    python = environment / 'Scripts' / 'python.exe'
    if not python.is_file() or not project.is_dir():
        raise RuntimeError(f'Set up {name.title()} Tools to generate these review previews.')
    entry = ['-m', 'photo_tools'] if name == 'photo' else [str(project / 'vt.py')]
    command = [str(python), '-X', 'utf8', *entry, *map(str, arguments), '--print-json']
    with TemporaryFile() as stdout, TemporaryFile() as stderr:
        code = run_bounded(command, 300, stderr, stdout=stdout, cwd=project,
                           env={**os.environ, 'PYTHONUTF8': '1'})
        stdout.seek(0)
        if code:
            stderr.seek(0)
            message = (stdout.read() or stderr.read()).decode('utf-8', errors='replace').strip()
            raise RuntimeError(f'{name.title()} Tools preview failed. {message[-1600:]}')
        return json.load(stdout)


def build_previews(bundle, items, run=run_tool):
    used = dict.fromkeys(PREVIEW_LIMITS, 0)
    slides = []
    overview = None
    for item in items:
        kind = item['kind']
        if not item['preview_requested']:
            continue
        count = len(item['sources']) if kind == 'image' else 1
        if used[kind] + count > PREVIEW_LIMITS[kind]:
            item['preview_status'] = 'limit_reached'
            continue
        used[kind] += count
        sources = [source['path'] for source in item['sources']]
        if kind == 'image' and count == 1:
            slides.append(item)
            continue
        stem = f"item-{item['id']:02d}"
        if kind == 'image':
            name = f'{stem}.webp'
            sheet = run('photo', ['contact-sheet', *sources, '-o', bundle/name, '--width', 900,
                                  '--columns', 2, '--label', 'none'])
            width = sheet['pages'][0]['width']
            centers = [round(50 * (tile['box'][0] + tile['box'][2]) / width, 2)
                       for tile in sheet['items']]
            item['previews'].append({'kind': 'image', 'name': name, 'caption_centers': centers})
        else:
            arguments = ['review-media', sources[-1], '-o', bundle/stem, '--width', 336]
            if len(sources) == 2:
                arguments += ['--against', sources[0]]
            for time in item['at']:
                arguments += ['--at', time]
            if item['range']:
                arguments += ['--range', *item['range']]
            report = run('video', arguments)['results'][0]['review']
            names = report['files']
            for name in names:
                if Path(name).name != name or not (bundle/stem/name).is_file():
                    raise RuntimeError('Video Tools returned an invalid preview file.')
                item['previews'].append({'kind': 'video' if name.endswith('.mp4') else 'image',
                                         'name': f'{stem}/{name}'})
    if slides:
        name = 'still-overview.webp'
        run('photo', ['contact-sheet', *(item['sources'][0]['path'] for item in slides),
                      '-o', bundle/name, '--width', 1100, '--label', 'number'])
        for index, item in enumerate(slides, 1):
            item['overview_number'] = index
        overview = {'name': name, 'ids': [item['id'] for item in slides]}
    return overview
