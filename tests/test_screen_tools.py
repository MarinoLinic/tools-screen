import argparse
import contextlib
import io
import json
from pathlib import Path
import shutil
import sys
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fixture_paths import test_artifact_path
import screen_tools as screen


class CaptureContracts(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)

    def args(self, **changes):
        values = dict(output=str(self.work/'capture.png'), source='desktop', window_title=None,
                      region=None, print_json=True)
        values.update(changes)
        return argparse.Namespace(**values)

    @unittest.skipUnless(shutil.which("ffmpeg") and shutil.which("ffprobe"), "FFmpeg required")
    def test_probe_reads_unicode_media_paths(self):
        path = self.work / "Čaj – 東京.mp4"
        screen.subprocess.run(
            ["ffmpeg", "-v", "error", "-n", "-f", "lavfi", "-i",
             "color=size=64x64:duration=0.2", "-c:v", "libx264", str(path)],
            check=True, timeout=30, creationflags=screen.HIDDEN)
        result = screen.probe(path)
        self.assertEqual(result["streams"][0]["codec_type"], "video")
        self.assertEqual(Path(result["format"]["filename"]), path)

    def test_screenshot_never_replaces_existing_file(self):
        path = self.work/'capture.png'
        path.write_bytes(b'keep me')
        out = io.StringIO()
        with patch.object(screen.subprocess, 'run') as run, contextlib.redirect_stdout(out):
            code = screen.run_screenshot(self.args())
        self.assertEqual(code, 1)
        self.assertEqual(path.read_bytes(), b'keep me')
        run.assert_not_called()
        self.assertEqual(json.loads(out.getvalue())['results'][0]['status'], 'failed')

    def test_recording_never_replaces_existing_file(self):
        path = self.work/'capture.mp4'
        path.write_bytes(b'keep me')
        with patch.object(screen.subprocess, 'Popen') as spawn, patch.object(screen, 'AudioCapture') as audio:
            for mode in ('none', 'both'):
                with self.assertRaises(FileExistsError):
                    screen.Recorder('ffmpeg').start(path, 'desktop', audio=mode)
        audio.assert_not_called()
        spawn.assert_not_called()
        self.assertEqual(path.read_bytes(), b'keep me')

    def test_default_recording_never_opens_audio_devices(self):
        recorder = screen.Recorder('ffmpeg')
        process = Mock()
        process.poll.return_value = 0
        process.communicate.return_value = (None, None)
        process.returncode = 0
        with patch.object(screen, 'input_options', return_value=[]), patch.object(screen, 'AudioCapture') as audio, patch.object(screen.subprocess, 'Popen', return_value=process), patch.object(screen.time, 'sleep'):
            recorder.start(self.work/'silent.mp4', 'desktop')
            recorder.stop()
        audio.assert_not_called()


if __name__ == '__main__':
    unittest.main()
