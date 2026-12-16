import json
from pathlib import Path
import shutil
import subprocess
import sys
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

    def save_review(self, **data):
        (self.bundle / 'review.json').write_text(
            json.dumps({'version': 1, 'status': 'saved', **data}), encoding='utf-8'
        )

    def cli(self, output, *arguments):
        call = subprocess.run([sys.executable, '-X', 'utf8', str(ROOT / 'screen_tools.py'),
                               'chat-preview', str(self.bundle / 'review.json'), '-o',
                               str(output), *arguments, '--print-json'],
                              check=False, capture_output=True, encoding='utf-8', timeout=60)
        result = json.loads(call.stdout)
        self.assertEqual(call.returncode, result['exit_code'], call.stderr)
        return result['results'][0]

    def test_refuses_a_preview_outside_the_saved_bundle(self):
        self.save_review(attachments=[{'kind': 'image', 'name': '../unexpected.png', 'label': 'Outside'}])
        output = self.work / 'unexpected.webp'
        report = self.cli(output)
        self.assertEqual(report['status'], 'failed')
        self.assertIn('outside', report['error'])
        self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
