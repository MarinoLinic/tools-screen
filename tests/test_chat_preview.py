import base64
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


from fixture_paths import test_artifact_path


ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(shutil.which('ffmpeg') and shutil.which('ffprobe'), 'FFmpeg and FFprobe are required')
class ChatPreviews(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)
        self.bundle = self.work / 'saved-review'
        self.bundle.mkdir()
        (self.bundle / 'index.html').write_text('<p>Full local evidence</p>', encoding='utf-8')

    def make_media(self, label, *arguments):
        file = self.bundle / label
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-nostdin',
                        '-filter_threads', '2', *arguments, '-threads', '1', str(file)],
                       check=True, capture_output=True, timeout=30)
        return file

    def save_review(self, **data):
        (self.bundle / 'review.json').write_text(json.dumps({'version': 1, 'status': 'saved', **data}),
                                                encoding='utf-8')

    def cli(self, output, *arguments):
        call = subprocess.run([sys.executable, '-X', 'utf8', str(ROOT / 'screen_tools.py'),
                               'chat-preview', str(self.bundle / 'review.json'), '-o',
                               str(output), *arguments, '--print-json'],
                              check=False, capture_output=True, encoding='utf-8', timeout=60)
        result = json.loads(call.stdout)
        self.assertEqual(call.returncode, result['exit_code'], call.stderr)
        return result['results'][0]

    def test_orders_saved_evidence_and_checks_complete_html_bytes(self):
        source = self.make_media('pair.png', '-f', 'lavfi', '-i', 'testsrc2=size=720x480',
                                 '-vf', 'noise=alls=16', '-frames:v', '1', '-update', '1')
        original = source.read_bytes()
        self.save_review(items=[{'id': 1, 'label': 'Earlier < newer',
                                 'previews': [{'kind': 'image', 'name': source.name,
                                               'caption_centers': [27, 73]}]}])
        html = self.work / 'comparison.html'
        result = self.cli(html, '--item', '1', '--max-bytes', '24000')
        self.assertEqual(result['status'], 'saved', result)
        payload = html.read_bytes()
        self.assertEqual(len(payload), result['payload_bytes'])
        self.assertLessEqual(len(payload), 24000)
        self.assertGreater(len(original), 24000)
        encoded = re.search(rb'data:image/webp;base64,([^"]+)', payload).group(1)
        media = base64.b64decode(encoded, validate=True)
        self.assertEqual(media[8:12], b'WEBP')
        self.assertEqual(len(media), result['media_bytes'])
        self.assertIn(b'Earlier &lt; newer', payload)
        self.assertIn(b'--center:27%">Before', payload)
        self.assertIn((self.bundle / 'index.html').as_uri().encode(), payload)
        self.assertEqual(source.read_bytes(), original)
        self.assertEqual(self.cli(html)['status'], 'failed')
        self.assertEqual(html.read_bytes(), payload)

        link = self.work / 'too-small.html'
        fallback = self.cli(link, '--item', '1', '--max-bytes', '512')
        self.assertEqual(fallback['status'], 'link_only', fallback)
        self.assertEqual(fallback['payload_bytes'], 0)
        self.assertFalse(link.exists())

    def test_trims_a_clip_keeps_audio_and_uses_actual_mp4_size(self):
        clip = self.make_media('recording.mp4', '-f', 'lavfi', '-i',
                               'testsrc2=size=640x360:rate=25:duration=3',
                               '-f', 'lavfi', '-i', 'sine=frequency=520:duration=3',
                               '-c:v', 'libx264', '-c:a', 'aac')
        self.save_review(attachments=[{'kind': 'video', 'name': clip.name, 'label': 'Playback'}])
        output = self.work / 'motion.mp4'
        result = self.cli(output, '--start', '1', '--duration', '1.4', '--max-bytes', '60000')
        self.assertEqual(result['status'], 'saved', result)
        self.assertTrue(result['audio'])
        self.assertAlmostEqual(result['duration'], 1.4, delta=0.07)
        self.assertEqual(result['payload_bytes'], output.stat().st_size)
        self.assertLessEqual(result['payload_bytes'], 60000)

        still = self.work / 'frame.webp'
        frame = self.cli(still, '--max-bytes', '24000')
        self.assertEqual(frame['status'], 'saved', frame)
        self.assertEqual(frame['payload_bytes'], still.stat().st_size)

    def test_refuses_a_preview_outside_the_saved_bundle(self):
        self.save_review(attachments=[{'kind': 'image', 'name': '../unexpected.png', 'label': 'Outside'}])
        output = self.work / 'unexpected.webp'
        report = self.cli(output)
        self.assertEqual(report['status'], 'failed')
        self.assertIn('outside', report['error'])
        self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
