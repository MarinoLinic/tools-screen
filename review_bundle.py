"""Local, disposable handoff bundles. Originals and previous bundles are preserved."""
from datetime import datetime, timezone
from html import escape
import json
import math
import os
from pathlib import Path
import re
import shutil
from urllib.parse import urlsplit
import uuid


DEFAULT_ROOT = Path.home() / 'agent-files' / 'trash' / 'project-reviews'


def review_root(value=None):
    return Path(value or os.environ.get('SCREEN_REVIEW_ROOT') or DEFAULT_ROOT).expanduser().resolve()


def project_slug(value):
    slug = re.sub(r'[^a-z0-9_-]+', '-', value.casefold()).strip('-_')[:64]
    reserved = {'con', 'prn', 'aux', 'nul', *(f'com{i}' for i in range(1, 10)), *(f'lpt{i}' for i in range(1, 10))}
    if not slug or slug in reserved:
        raise ValueError('Use a project name containing letters or digits, excluding Windows reserved names.')
    return slug


def validate_args(args):
    project_slug(args.project)
    if not args.title.strip() or not args.summary.strip():
        raise ValueError('A title and a concrete summary are required.')
    if args.record_seconds is not None:
        if not math.isfinite(args.record_seconds) or not 0 < args.record_seconds <= 120:
            raise ValueError('--record-seconds must be greater than 0 and at most 120.')
        if args.kind != 'visual' or args.video:
            raise ValueError('--record-seconds needs --kind visual and cannot combine with --video.')
    if args.kind == 'visual' and not (args.video or args.record_seconds or args.image):
        raise ValueError('A visual review needs --record-seconds, --video, or an explicit screenshot fallback with --image.')
    if args.kind == 'visual' and not (args.video or args.record_seconds) and not args.limitation:
        raise ValueError('A screenshot-only review needs --limitation explaining why recording was unavailable.')
    if args.preview_url:
        url = urlsplit(args.preview_url)
        if url.scheme not in ('http', 'https') or not url.netloc or url.username or url.password:
            raise ValueError('--preview-url must be an HTTP(S) URL without embedded credentials.')
    paths = [(args.video, 'video')] if args.video else []
    paths += [(p, 'image') for p in args.image] + [(p, 'artifact') for p in args.artifact]
    if len(paths) > 16:
        raise ValueError('A review supports at most 16 attached files.')
    for value, kind in paths:
        path = Path(value).expanduser().resolve()
        if not path.is_file():
            raise ValueError(f'Attachment is not a file: {path}')
        if kind == 'video' and path.suffix.lower() not in ('.mp4', '.webm'):
            raise ValueError('Review video must be MP4 or WebM.')
        if kind == 'image' and path.suffix.lower() not in ('.png', '.jpg', '.jpeg', '.webp'):
            raise ValueError('Review images must be PNG, JPEG or WebP.')
    return paths


def markdown(data):
    lines = [f"# {data['title']}", '', data['summary'], '']
    for heading, key in [('Changed', 'changes'), ('Checks', 'checks'), ('Remaining limitations', 'limitations')]:
        if data[key]:
            lines += [f'## {heading}', '', *[f'- {item}' for item in data[key]], '']
    if 'items' in data:
        lines += ['## Evidence', '']
        for item in data['items']:
            links = ' · '.join(f"[{source_label(source)}]({source['uri']})" for source in item['sources'])
            lines.append(f"{item['id']}. {item['label']} — {links}")
            lines.extend(f"   - [Preview]({preview['name']})" for preview in item['previews'])
        if data['overview']:
            lines += ['', f"[Still overview]({data['overview']['name']})"]
        lines.append('')
    else:
        lines += ['## Evidence', '', *[f"- [{a['name']}]({a['name']})" for a in data['attachments']], '']
    if data.get('preview_url'):
        lines += [f"Current preview: {data['preview_url']}", '']
    if data.get('project_path'):
        lines += [f"Project source: `{data['project_path']}`", '']
    return '\n'.join(lines)


def source_label(source):
    return {'path': 'Open original', 'before': 'Open before', 'after': 'Open after'}[source['role']]


def ordered_evidence(data):
    parts = ['<section class="ordered-evidence" aria-labelledby="evidence"><h2 id="evidence">Evidence</h2>']
    if overview := data['overview']:
        parts.append(f'<figure class="still-overview"><img src="{escape(overview["name"])}" alt="Numbered overview of selected still images"><figcaption>Selected stills</figcaption></figure>')
    parts.append('<ol class="evidence-list">')
    for item in data['items']:
        index, label = item['id'], escape(item['label'])
        parts.append(f'<li value="{index}" class="evidence-item"><div class="evidence-row"><h3>{label}</h3>')
        if number := item.get('overview_number'):
            parts.append(f'<span class="evidence-note">Still {number}</span>')
        if item.get('preview_status') == 'limit_reached':
            parts.append('<span class="evidence-note">Original only</span>')
        parts.append('<div class="source-links">')
        for source in item['sources']:
            parts.append(f'<a href="{escape(source["uri"], quote=True)}">{source_label(source)}</a>')
        parts.append('</div></div>')
        if item['previews']:
            parts.append('<div class="item-previews">')
            for preview in item['previews']:
                path = escape(preview['name'], quote=True)
                if preview['kind'] == 'video':
                    parts.append(f'<video controls playsinline preload="metadata" aria-label="{label} motion excerpt" src="{path}"></video>')
                else:
                    captions = ''
                    if centers := preview.get('caption_centers'):
                        labels = ''.join(f'<span style="--center:{center}%">{name}</span>'
                                         for center, name in zip(centers, ('Before', 'After')))
                        captions = f'<figcaption class="pair-labels">{labels}</figcaption>'
                    parts.append(f'<figure>{captions}<img src="{path}" alt="{label} preview" loading="lazy"></figure>')
            parts.append('</div>')
        parts.append('</li>')
    parts.append('</ol></section>')
    return parts


def html_report(data):
    e = escape
    body = [f"<h1>{e(data['title'])}</h1>", f"<p class=summary>{e(data['summary'])}</p>"]
    for a in data['attachments']:
        name = e(a['name'], quote=True)
        if a['kind'] == 'video':
            body.append(f'<video controls playsinline preload="metadata" src="{name}"></video>')
        elif a['kind'] == 'image':
            body.append(f'<figure><img src="{name}" alt="{e(a["label"], quote=True)}" loading="lazy"></figure>')
    if 'items' in data:
        body.extend(ordered_evidence(data))
    if data.get('preview_url'):
        body.append(f'<p><a href="{e(data["preview_url"], quote=True)}" target="_blank" rel="noopener">Open current project preview</a></p>')
    for heading, key in [('Changed', 'changes'), ('Checks', 'checks'), ('Remaining limitations', 'limitations')]:
        if data[key]:
            body += [f'<section><h2>{heading}</h2><ul>', *[f'<li>{e(item)}</li>' for item in data[key]], '</ul></section>']
    if data['attachments']:
        body += ['<section><h2>Files</h2><ul class=files>']
        for a in data['attachments']:
            body.append(f'<li><a href="{e(a["name"], quote=True)}">{e(a["label"])}</a> <span>{a["bytes"]:,} bytes</span></li>')
        body.append('</ul></section>')
    if data.get('project_path'):
        body.append(f'<p class=source>Source: <code>{e(data["project_path"])}</code></p>')
    layout = ' class="ordered"' if 'items' in data else ''
    return '''<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>''' + e(data['title']) + '''</title>
<style>
:root{color-scheme:dark light;font-family:var(--font-sans,system-ui,sans-serif);color:var(--foreground,light-dark(#172025,#e6edf1));--review-muted:var(--muted-foreground,light-dark(#52616a,#a3b3bd));--review-line:var(--border,light-dark(#ccd5dc,#33434d));--review-link:var(--primary,light-dark(#1758a0,#89c3ff))}
*{box-sizing:border-box}html,body{margin:0;background:transparent}main{max-width:900px;margin:0 auto}h1{font-size:clamp(1.5rem,5vw,2.15rem);line-height:1.2;margin:0 0 12px}h2{font-size:1.05rem;margin:0 0 12px}p,li{line-height:1.6}p{margin:0 0 20px}.summary{font-size:1.04rem;color:var(--review-muted)}section{padding:22px 0;border-top:1px solid var(--review-line)}ul{padding-left:22px;margin:0}li+li{margin-top:7px}a{color:var(--review-link);text-underline-offset:3px}video,img{display:block;width:100%;height:auto;border-radius:var(--radius,10px)}video{max-height:560px;margin:20px 0}figure{margin:20px 0}.files span,.source{color:var(--review-muted);font-size:.85rem}.files span{white-space:nowrap}code{overflow-wrap:anywhere}a{overflow-wrap:anywhere}@media(prefers-reduced-motion:reduce){*{scroll-behavior:auto}}
.ordered{background:var(--background,light-dark(#f7f8f6,#111a1d));--review-link:var(--primary,light-dark(#036458,#9be1d2))}
.ordered main{padding:clamp(24px,6vw,68px) clamp(17px,4vw,36px) 36px}
.ordered h1{font-size:clamp(1.9rem,5vw,3rem);letter-spacing:-.045em;overflow-wrap:anywhere}
.ordered .summary{max-width:65ch;margin-bottom:26px}
.ordered-evidence h2{margin-bottom:14px}
.still-overview{margin:0 0 18px}
.still-overview figcaption,.evidence-note,.pair-labels{font-size:.84rem;color:var(--review-muted)}
.still-overview figcaption{margin-top:6px}
.evidence-list{padding-left:31px;margin:0}
.evidence-item{margin:0;padding:10px 0;border-top:1px solid var(--review-line)}
.evidence-item::marker{font-size:.88rem;color:var(--review-muted);font-variant-numeric:tabular-nums}
.evidence-row{display:flex;align-items:baseline;gap:4px 12px;flex-wrap:wrap}
.evidence-row h3{margin:0;font-size:1rem;font-weight:650;min-width:0;overflow-wrap:anywhere}
.source-links{margin-left:auto;display:flex;align-items:center;gap:12px;flex-wrap:wrap}
.source-links a{display:inline-flex;align-items:center;min-height:34px;font-size:.88rem}
.item-previews{display:grid;gap:8px;margin:6px 0 2px}
.item-previews figure,.item-previews video{margin:0}
.pair-labels{position:relative;min-height:1.6em;margin:0 0 4px}
.pair-labels span{position:absolute;left:clamp(24px,var(--center),calc(100% - 24px));transform:translateX(-50%)}
.ordered a:focus-visible{outline:2px solid currentColor;outline-offset:3px;border-radius:2px}
@media(max-width:520px){.evidence-list{padding-left:24px}.source-links{flex-basis:100%;margin-left:0}.source-links a{min-height:44px}}
</style></head><body''' + layout + '''><main>''' + '\n'.join(body) + '</main></body></html>\n'


def create_review(args, capture, probe):
    paths = validate_args(args)
    # Validate supplied media before allocating a bundle. No media is fabricated.
    media = {str(Path(p).expanduser().resolve()): probe(Path(p).expanduser().resolve())
             for p, kind in paths if kind in ('video', 'image')}
    now, bundle = new_bundle(args.root, args.project)
    attachments = []

    def add_file(source, kind, info=None):
        source = Path(source).expanduser().resolve()
        number = len(attachments) + 1
        suffix = source.suffix.lower() if re.fullmatch(r'\.[a-z0-9]{1,10}', source.suffix.lower()) else '.bin'
        name = f'{kind}-{number:02d}{suffix}'
        target = bundle/name
        shutil.copy2(source, target)
        item = {'kind': kind, 'name': name, 'label': source.name, 'bytes': target.stat().st_size}
        if info:
            item['media'] = info
        attachments.append(item)

    if args.record_seconds:
        result = capture(bundle/'walkthrough.mp4', args)
        path = Path(result['files'][0])
        attachments.append({'kind': 'video', 'name': path.name, 'label': 'Walkthrough',
                            'bytes': path.stat().st_size, 'media': result['media']})
    for value, kind in paths:
        add_file(value, kind, media.get(str(Path(value).expanduser().resolve())))
    data = {'version': 1, 'status': 'saved', 'created_at': now.isoformat(), 'project': args.project,
            'kind': args.kind, 'title': args.title, 'summary': args.summary, 'changes': args.change,
            'checks': args.check, 'limitations': args.limitation, 'preview_url': args.preview_url,
            'project_path': str(Path(args.project_path).expanduser().resolve()) if args.project_path else None,
            'attachments': attachments}
    return publish(bundle, data)


def new_bundle(root_value, project):
    now = datetime.now(timezone.utc)
    root = review_root(root_value)
    bundle = root / project_slug(project) / (now.strftime('%Y%m%dT%H%M%S') + '-' + uuid.uuid4().hex[:8])
    bundle.mkdir(parents=True, exist_ok=False)
    try:
        with (root/'README.md').open('x', encoding='utf-8') as file:
            file.write('# Temporary project reviews\n\nEach project has timestamped review folders. Open index.html or review.md inside one. Recordings, screenshots and copied evidence are disposable; original source files remain in their repositories. Use screen reviews --print-json to list bundles. Nothing here is automatically deleted. Clear this folder through the normal Windows Recycle Bin when you choose. Local preview links work only while their project server is running.\n')
    except FileExistsError:
        pass
    return now, bundle


def create_ordered_review(manifest, root):
    from ordered_review import build_previews, load_manifest

    data = load_manifest(manifest)
    now, bundle = new_bundle(root, data['project'])
    data['overview'] = build_previews(bundle, data['items'])
    data.update(status='saved', created_at=now.isoformat(), attachments=[])
    return publish(bundle, data)


def publish(bundle, data):
    (bundle/'review.md').write_text(markdown(data), encoding='utf-8')
    (bundle/'index.html').write_text(html_report(data), encoding='utf-8')
    # The manifest is the publish marker; partial reports are never advertised.
    (bundle/'review.json').write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    files = [str(bundle/'index.html'), str(bundle/'review.md'), str(bundle/'review.json')]
    files += [str(bundle/a['name']) for a in data['attachments']]
    if 'items' in data:
        if data['overview']:
            files.append(str(bundle/data['overview']['name']))
        files += [str(bundle/a['name']) for item in data['items'] for a in item['previews']]
    return {'bundle': str(bundle), 'files': files, 'kind': data['kind']}


def list_reviews(root_value=None, project=None):
    root = review_root(root_value)
    folder = root/project_slug(project) if project else root
    results = []
    for file in folder.glob('*/review.json' if project else '*/*/review.json'):
        try:
            data = json.loads(file.read_text(encoding='utf-8'))
            if data.get('status') != 'saved' or not all((file.parent/name).is_file() for name in ('index.html', 'review.md')):
                continue
            size = sum(p.stat().st_size for p in file.parent.rglob('*') if p.is_file())
            results.append({'project': data['project'], 'title': data['title'], 'kind': data['kind'],
                            'created_at': data['created_at'], 'bytes': size, 'bundle': str(file.parent),
                            'review': str(file.parent/'index.html')})
        except (OSError, ValueError, KeyError):
            # Partial/foreign folders remain on disk without breaking discovery.
            continue
    return {'root': str(root), 'reviews': sorted(results, key=lambda item: item['created_at'], reverse=True)}
