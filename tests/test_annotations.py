import contextlib
import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest.mock import Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import media_annotations as annotations
from fixture_paths import test_artifact_path
import screen_tools as screen


class AnnotationContracts(unittest.TestCase):
    def test_existing_destination_refused_before_reading_source(self):
        work = test_artifact_path()
        work.mkdir(parents=True)
        output = work/'existing.png'; output.write_bytes(b'preserve')
        probe = Mock()
        with self.assertRaises(FileExistsError):
            annotations.annotate_media('missing.png', output, 'missing.json', probe=probe, ffmpeg='ffmpeg')
        probe.assert_not_called()
        self.assertEqual(output.read_bytes(), b'preserve')


@unittest.skipUnless(shutil.which('ffmpeg') and shutil.which('ffprobe') and shutil.which('powershell.exe'),
                     'Installed Windows media tools required')
class AnnotationExports(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)

    def ffmpeg(self, *args):
        subprocess.run([shutil.which('ffmpeg'), '-hide_banner', '-loglevel', 'error', '-nostdin', '-n', *map(str, args)],
                       check=True, capture_output=True, timeout=30, creationflags=screen.HIDDEN)

    def export(self, source, spec, output):
        path = self.work/'spec.json'; path.write_text(json.dumps(spec, ensure_ascii=False), encoding='utf8')
        result = io.StringIO()
        with contextlib.redirect_stdout(result):
            code = screen.main(['annotate', str(source), '--spec', str(path), '--output', str(output), '--print-json'])
        data = json.loads(result.getvalue())
        self.assertEqual(code, 0, data)
        return data['results'][0]

    def rgb(self, path, x, y, timestamp=None):
        command = [shutil.which('ffmpeg'), '-v', 'error']
        if timestamp is not None: command += ['-ss', str(timestamp)]
        command += ['-i', str(path), '-vf', f'format=rgb24,crop=1:1:{x}:{y}', '-frames:v', '1', '-f', 'rawvideo', 'pipe:1']
        return subprocess.run(command, check=True, capture_output=True, timeout=20, creationflags=screen.HIDDEN).stdout

    def test_image_crop_shapes_literal_unicode_and_original_preserved(self):
        source = self.work/'source.png'; output = self.work/'annotated.png'
        self.ffmpeg('-f', 'lavfi', '-i', 'color=c=0x172536:s=640x360', '-frames:v', '1', '-update', '1', source)
        before = hashlib.sha256(source.read_bytes()).hexdigest()
        result = self.export(source, {'crop': [10, 20, 321, 181], 'annotations': [
            {'type': 'rectangle', 'x': 20, 'y': 20, 'width': 70, 'height': 40, 'color': '#ff0000', 'stroke': 6},
            {'type': 'arrow', 'from': [200, 100], 'to': [95, 50], 'color': '#ffff00'},
            {'type': 'circle', 'x': 240, 'y': 20, 'width': 45, 'height': 45, 'color': '#00ff00'},
            {'type': 'symbol', 'symbol': 'check', 'x': 20, 'y': 90, 'width': 35, 'height': 35},
            {'type': 'symbol', 'symbol': 'cross', 'x': 70, 'y': 90, 'width': 35, 'height': 35},
            {'type': 'symbol', 'symbol': 'plus', 'x': 120, 'y': 90, 'width': 35, 'height': 35},
            {'type': 'text', 'x': 10, 'y': 135, 'size': 16, 'text': "Žuta: 100% 'safe' [x]", 'background': '#000000cc', 'color': '#ffffff'},
        ]}, output)
        video = next(s for s in result['media']['streams'] if s['codec_type'] == 'video')
        self.assertEqual((video['width'], video['height']), (321, 181))
        self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(), before)
        self.assertEqual(self.rgb(output, 40, 22), bytes((255, 0, 0)))
        self.assertEqual(result['annotation_count'], 7)

    def test_video_focus_moves_annotations_and_returns_to_full_frame_with_audio(self):
        source=self.work/'source-audio.mp4';output=self.work/'focused.mp4'
        self.ffmpeg('-f','lavfi','-i','color=c=0x172536:s=320x180:r=10:d=3',
                    '-f','lavfi','-i','sine=frequency=440:duration=3','-c:v','libx264','-pix_fmt','yuv420p','-c:a','aac',source)
        before=hashlib.sha256(source.read_bytes()).hexdigest()
        result=self.export(source,{'annotations':[
            {'type':'rectangle','x':230,'y':80,'width':20,'height':20,'color':'#00ff00','fill':'#00ff00'},
            {'type':'arrow','from':[120,60],'to':[226,85],'start':.3,'end':2.7},
            {'type':'text','x':15,'y':15,'text':'Focus','size':14,'start':.3,'end':2.7},
            {'type':'circle','x':225,'y':75,'width':30,'height':30,'color':'#ffffff','start':.3,'end':2.7},
            {'type':'symbol','symbol':'check','x':15,'y':130,'width':25,'height':25,'start':.3,'end':2.7},
            {'type':'highlight','x':30,'y':55,'width':50,'height':20,'start':.3,'end':2.7}],
            'zoom':[{'scale':2,'center':[240,90],'start':.5,'end':2.5,'transition':.5}]},output)
        stream=next(s for s in result['media']['streams'] if s['codec_type']=='video')
        self.assertEqual(stream['avg_frame_rate'],'10/1')
        self.assertEqual(int(stream['nb_frames']),30)
        self.assertAlmostEqual(float(stream['duration']),3,places=2)
        self.assertFalse(result['silent'])
        for t in (.1,2.8):
            self.assertGreater(self.rgb(output,240,90,t)[1],220)
            self.assertLess(self.rgb(output,160,90,t)[1],100)
        self.assertGreater(self.rgb(output,160,90,1.5)[1],220)
        tone=subprocess.run([shutil.which('ffmpeg'),'-v','error','-i',str(output),'-map','0:a:0','-f','s16le','-'],
                            check=True,capture_output=True,timeout=20,creationflags=screen.HIDDEN).stdout
        self.assertTrue(any(tone))
        self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(),before)
        muted=self.export(source,{'audio':'mute'},self.work/'muted.mp4')
        self.assertTrue(muted['silent'])
        subprocess.run([shutil.which('ffmpeg'),'-v','error','-i',str(output),'-f','null','-'],
                       check=True,capture_output=True,timeout=20,creationflags=screen.HIDDEN)


if __name__ == '__main__':
    unittest.main()
