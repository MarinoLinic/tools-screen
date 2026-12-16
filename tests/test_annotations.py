import argparse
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
    def test_crop_and_coordinates_are_relative_to_crop(self):
        crop, groups = annotations.validate_spec({'crop': [20, 30, 200, 100], 'annotations': [
            {'type': 'rectangle', 'x': 0, 'y': 0, 'width': 200, 'height': 100}]}, 640, 360)
        self.assertEqual(crop, [20, 30, 200, 100])
        self.assertEqual(len(groups), 1)
        with self.assertRaises(ValueError):
            annotations.validate_spec({'crop': [20, 30, 200, 100], 'annotations': [
                {'type': 'rectangle', 'x': 190, 'y': 0, 'width': 20, 'height': 10}]}, 640, 360)

    def test_invalid_geometry_and_unknown_fields_rejected(self):
        bad = [
            {'crop': [-1, 0, 10, 10]}, {'crop': [0, 0, 999, 10]},
            {'crop': [0.5, 0, 10, 10]}, {'annotations': 'not an array'},
            {'annotations': [{'type': []}]},
            {'annotations': [{'type': 'arrow', 'from': [0, 0], 'to': [0, 0]}]},
            {'annotations': [{'type': 'text', 'x': float('nan'), 'y': 1, 'text': 'x'}]},
            {'annotations': [{'type': 'text', 'x': 1, 'y': 1, 'text': 'x', 'color': 'red;movie=bad'}]},
            {'annotations': [{'type': 'text', 'x': 1, 'y': 1, 'text': 'x', 'colour': '#ff0000'}]},
            {'annotations': [{'type': 'symbol', 'x': 1, 'y': 1, 'width': 20, 'height': 20, 'symbol': 'unknown'}]},
        ]
        for spec in bad:
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                annotations.validate_spec(spec, 640, 360)

    def test_video_timings_validated_and_grouped(self):
        a = {'type': 'text', 'x': 1, 'y': 1, 'text': 'label', 'start': 1, 'end': 2}
        _, groups = annotations.validate_spec({'annotations': [a, a]}, 640, 360, 3)
        self.assertEqual(groups[0][0], (1, 2))
        self.assertEqual(len(groups[0][1]), 2)
        _, separate = annotations.validate_spec({'annotations': [a, dict(a, start=0), a]}, 640, 360, 3)
        self.assertEqual([timing for timing, _ in separate], [(1, 2), (0, 2), (1, 2)])
        for item in [dict(a, start=-1), dict(a, end=4), dict(a, end=1)]:
            with self.assertRaises(ValueError):
                annotations.validate_spec({'annotations': [item]}, 640, 360, 3)
        with self.assertRaises(ValueError):
            annotations.validate_spec({'annotations': [a]}, 640, 360)

    def test_existing_destination_refused_before_reading_source(self):
        work = test_artifact_path()
        work.mkdir(parents=True)
        output = work/'existing.png'; output.write_bytes(b'preserve')
        probe = Mock()
        with self.assertRaises(FileExistsError):
            annotations.annotate_media('missing.png', output, 'missing.json', probe=probe, ffmpeg='ffmpeg')
        probe.assert_not_called()
        self.assertEqual(output.read_bytes(), b'preserve')

    def test_zoom_geometry_timing_and_overlap(self):
        focus = {'scale': 2, 'center': [240, 90], 'start': .5, 'end': 2, 'transition': .25}
        self.assertEqual(annotations.validate_zoom([focus], 320, 180, 3)[0], focus)
        for bad in [dict(focus, scale=9), dict(focus, center=[321, 0]), dict(focus, center=[True, 0]),
                    dict(focus, transition=1), dict(focus, end=.5), dict(focus, unknown=1)]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                annotations.validate_spec({'zoom': [bad]}, 320, 180, 3)
        with self.assertRaises(ValueError):
            annotations.validate_spec({'zoom': [focus, dict(focus, start=1)]}, 320, 180, 3)
        with self.assertRaises(ValueError):
            annotations.validate_spec({'zoom': [focus]}, 320, 180)
        self.assertEqual(len(annotations.validate_zoom([dict(focus, start=2, end=3), focus], 320, 180, 3)), 2)

    def test_highlight_uses_the_shared_rectangle_renderer(self):
        spec={'annotations': [{'type': 'highlight', 'x': 5, 'y': 5, 'width': 20, 'height': 10}]}
        for duration in (None, 3):
            _, groups=annotations.validate_spec(spec, 320, 180, duration)
            item=groups[0][1][0]
            self.assertEqual(item['type'], 'rectangle')
            self.assertEqual(item['fill'], '#ffd60a44')

    def test_audio_requires_an_explicit_valid_video_mode(self):
        for mode in ['preserve', 'mute']:
            annotations.validate_spec({'audio': mode}, 320, 180, 3)
        for spec, duration in [({'audio':'unknown'},3),({'audio':'mute'},None)]:
            with self.assertRaises(ValueError):annotations.validate_spec(spec,320,180,duration)

    def test_parser_requires_spec_and_output(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            screen.build_parser().parse_args(['annotate', 'input.png'])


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

    def test_video_timed_overlay_padding_silent_and_full_decode(self):
        source = self.work/'source.mp4'; output = self.work/'annotated.mp4'
        self.ffmpeg('-f', 'lavfi', '-i', 'color=c=0x172536:s=320x180:r=10:d=2', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', source)
        result = self.export(source, {'crop': [0, 0, 319, 179], 'annotations': [
            {'type': 'rectangle', 'x': 20, 'y': 20, 'width': 80, 'height': 60,
             'color': '#ff0000', 'fill': '#ff0000', 'start': 0.3, 'end': 1.2}
        ]}, output)
        stream = next(s for s in result['media']['streams'] if s['codec_type'] == 'video')
        self.assertEqual((stream['width'], stream['height']), (320, 180))
        self.assertFalse(any(s['codec_type'] == 'audio' for s in result['media']['streams']))
        early, visible, late = [self.rgb(output, 50, 50, t) for t in (0.1, 0.6, 1.6)]
        self.assertGreater(visible[0], 220)
        self.assertLess(early[0], 60)
        self.assertLess(late[0], 60)
        subprocess.run([shutil.which('ffmpeg'), '-v', 'error', '-i', str(output), '-f', 'null', '-'],
                       check=True, capture_output=True, timeout=20, creationflags=screen.HIDDEN)

    def test_static_focus_keeps_dimensions_and_centers_selected_pixels(self):
        source=self.work/'focus.png';output=self.work/'focused.png'
        self.ffmpeg('-f','lavfi','-i','color=c=0x172536:s=320x180,drawbox=x=230:y=80:w=20:h=20:color=lime:t=fill',
                    '-frames:v','1','-update','1',source)
        before=hashlib.sha256(source.read_bytes()).hexdigest()
        result=self.export(source,{'zoom':[{'scale':2,'center':[240,90]}]},output)
        video=next(s for s in result['media']['streams'] if s['codec_type']=='video')
        self.assertEqual((video['width'],video['height']),(320,180))
        self.assertGreater(self.rgb(output,160,90)[1],220)
        self.assertEqual(hashlib.sha256(source.read_bytes()).hexdigest(),before)
        edge=self.work/'edge-focus.png'
        self.export(source,{'zoom':[{'scale':2,'center':[320,180]}]},edge)
        self.assertGreater(self.rgb(edge,160,5)[1],220)
        # At the lower-right edge the picture must fill the canvas, without a black gap.
        self.assertGreater(self.rgb(edge,300,160)[2],30)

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
