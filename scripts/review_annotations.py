"""Create a bounded, share-safe annotation/zoom example without desktop capture."""
import argparse
import base64
import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import screen_tools as screen


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='New review folder; existing files are refused.')
    folder = parser.parse_args().output.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    ffmpeg = shutil.which('ffmpeg')

    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-nostdin', '-n', *map(str, args)],
                       check=True, capture_output=True, timeout=60, creationflags=screen.HIDDEN)

    def annotate(source, spec, target, name):
        recipe = folder / (name+'.json')
        if recipe.exists(): raise FileExistsError(recipe)
        recipe.write_text(json.dumps(spec, indent=2), encoding='utf-8')
        code = screen.main(['annotate', str(source), '--spec', str(recipe), '--output', str(target), '--print-json'])
        if code: raise RuntimeError('Annotation review export failed.')

    blank = folder/'blank.png'
    source = folder/'reference.png'
    run('-f','lavfi','-i','color=c=0x172536:s=800x450','-frames:v','1','-update','1',blank)
    annotate(blank, {'annotations': [
        {'type':'text','x':35,'y':24,'text':'Point-focused zoom','size':30,'color':'#f1f5f8'},
        {'type':'text','x':35,'y':75,'text':'Generated reference footage','size':16,'color':'#adbdce'},
        {'type':'rectangle','x':50,'y':145,'width':330,'height':200,'color':'#426277','fill':'#203346'},
        {'type':'rectangle','x':420,'y':145,'width':330,'height':200,'color':'#426277','fill':'#203346'},
        {'type':'text','x':145,'y':220,'text':'Point A','size':22,'color':'#adbdce'},
        {'type':'text','x':535,'y':220,'text':'Point B','size':22,'color':'#f1f5f8'},
        {'type':'text','x':35,'y':386,'text':'Timed marks and zoom use the same saved-media renderer.','size':18,'color':'#adbdce'}
    ]}, source, 'reference')
    recording = folder/'source.mp4'
    run('-loop','1','-framerate','15','-i',source,'-t','6','-c:v','libx264','-pix_fmt','yuv420p',recording)
    markings = [
        {'type':'highlight','x':470,'y':205,'width':220,'height':66,'start':.6,'end':5.2},
        {'type':'arrow','from':[400,290],'to':[530,250],'color':'#ff8c64','stroke':4,'start':.6,'end':5.2},
        {'type':'circle','x':685,'y':220,'width':34,'height':34,'color':'#8cdec8','stroke':3,'start':.6,'end':5.2},
        {'type':'text','x':475,'y':156,'text':'Chosen point','size':19,'color':'#ffffff','background':'#172536ee','start':.6,'end':5.2},
        {'type':'symbol','symbol':'check','x':430,'y':218,'width':30,'height':30,'color':'#8cdec8','start':.6,'end':5.2}
    ]
    movie = folder/'zoom-annotations.mp4'
    annotate(recording, {'annotations':markings,'zoom':[{'scale':2,'center':[580,240],'start':1.2,'end':4.8,'transition':.6}]}, movie, 'video-notes')
    still = folder/'zoom-annotations.png'
    annotate(source, {'annotations':[{k:v for k,v in mark.items() if k not in {'start','end'}} for mark in markings],
                      'zoom':[{'scale':2,'center':[580,240]}]}, still, 'image-notes')
    for label, at in [('before',.2),('entering',1.5),('focused',3),('leaving',4.5),('after',5.6)]:
        run('-ss',at,'-i',movie,'-frames:v','1','-update','1',folder/(label+'.png'))
    video_data='data:video/mp4;base64,'+base64.b64encode(movie.read_bytes()).decode('ascii')
    poster='data:image/png;base64,'+base64.b64encode((folder/'focused.png').read_bytes()).decode('ascii')
    html='''<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<style>body{margin:0;font-family:var(--font-sans,system-ui);color:var(--foreground)}video{width:100%;display:block;border-radius:var(--radius,10px)}p{font-size:13px;color:var(--muted-foreground);margin:10px 0}</style>
<video controls muted playsinline preload="metadata" poster="'''+poster+'" src="'+video_data+'''"></video><p>6 seconds · Highlight, arrow, label, circle, and zoom in and out</p></html>'''
    (folder/'review.html').write_text(html,encoding='utf-8')
    print(json.dumps({'movie':str(movie),'still':str(still),'review':str(folder/'review.html')}))


if __name__=='__main__':main()
