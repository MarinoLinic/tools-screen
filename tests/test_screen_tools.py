import argparse
import contextlib
import io
import json
from pathlib import Path
import shutil
import sys
import unittest
from unittest.mock import patch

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

    def test_screenshot_rejects_mislabelled_format(self):
        with contextlib.redirect_stdout(io.StringIO()), patch.object(screen.subprocess, 'run') as run:
            self.assertEqual(screen.run_screenshot(self.args(output=str(self.work/'bad.jpg'))), 1)
        run.assert_not_called()

    def test_window_requires_exact_visible_title(self):
        with patch.object(screen, 'visible_window_titles', return_value=['Exact title']):
            with self.assertRaises(ValueError):
                screen.source_from(self.args(source='window', window_title='Exact'))
            self.assertEqual(screen.source_from(self.args(source='window', window_title='Exact title')), 'title=Exact title')

    def test_window_title_is_not_silently_ignored(self):
        with self.assertRaises(ValueError):
            screen.source_from(self.args(window_title='Window'))

    def test_invalid_regions_fail_before_capture(self):
        for region in ([0, 0, 0, 10], [0, 0, 10, -1], [0, 0, 999999, 10]):
            with self.assertRaises(ValueError):
                screen.input_options('desktop', 15, region)
        with self.assertRaises(ValueError):
            screen.input_options('title=Window', 15, [0, 0, 10, 10])

    def test_nonfinite_or_negative_duration_rejected(self):
        for duration in ('nan', 'inf', '-1', '0'):
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
                screen.main(['record', '--duration', duration])
            self.assertEqual(raised.exception.code, 2)

    def test_failed_encoder_does_not_report_saved(self):
        fake = screen.subprocess.CompletedProcess([], 1, '', 'encoder failed')
        out = io.StringIO()
        with patch.object(screen, 'input_options', return_value=[]), patch.object(screen, 'ffmpeg_executable', return_value='ffmpeg'), patch.object(screen.subprocess, 'run', return_value=fake), contextlib.redirect_stdout(out):
            self.assertEqual(screen.run_screenshot(self.args()), 1)
        result = json.loads(out.getvalue())['results'][0]
        self.assertEqual(result['files'], [])
        self.assertEqual(result['error'], 'encoder failed')

    def test_probe_rejects_empty_streams(self):
        path = self.work/'bad.mp4'
        path.write_bytes(b'bad')
        fake = screen.subprocess.CompletedProcess([], 0, '{"streams": []}', '')
        with patch.object(screen.shutil, 'which', return_value='ffprobe'), patch.object(screen.subprocess, 'run', return_value=fake):
            with self.assertRaises(RuntimeError):
                screen.probe(path)


if __name__ == '__main__':
    unittest.main()
