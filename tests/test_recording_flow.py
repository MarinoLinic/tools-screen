"""Exercise Recorder and the recovery CLI with generated video, without capture devices."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time
import unittest
from unittest.mock import patch

from fixture_paths import test_artifact_path
import screen_tools as screen
from recording_recovery import SessionLock


@unittest.skipUnless(shutil.which("ffmpeg") and shutil.which("ffprobe"), "FFmpeg required")
class RecordingFlow(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)
        self.recorder = None

    def tearDown(self):
        if self.recorder and self.recorder.process is not None:
            self.recorder.stop()

    def start(self, name):
        self.recorder = screen.Recorder()
        with patch.object(screen, "input_options", return_value=[
            "-re", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=15",
        ]):
            self.recorder.start(self.work / name, "desktop", fps=15, duration=20)
        return self.recorder

    def test_clean_stop_publishes_only_after_full_decode(self):
        recorder = self.start("Čaj-clean.mp4")
        self.assertEqual(recorder.state, "recording")
        self.assertFalse(recorder.output.exists())
        with self.assertRaises(RuntimeError):
            SessionLock(recorder.session).acquire()
        path, details = recorder.stop()
        self.assertEqual(details, "")
        self.assertTrue(path.is_file())
        self.assertEqual(recorder.state, "saved")
        self.assertTrue(recorder.video_output.is_file())
        receipt = json.loads((recorder.session / "capture.json").read_text(encoding="utf-8"))
        self.assertEqual(receipt["state"], "saved")
        with SessionLock(recorder.session):
            pass

    def test_forced_encoder_exit_retains_original_and_cli_recovers_new_output(self):
        recorder = self.start("interrupted.mp4")
        deadline = time.monotonic() + 10
        while not recorder.written_progress()["completed_fragments"]:
            self.assertLess(time.monotonic(), deadline, "No complete fragment was written")
            time.sleep(.1)
        subprocess.run(["taskkill", "/PID", str(recorder.process.pid), "/T", "/F"],
                       capture_output=True, check=True, creationflags=screen.HIDDEN)
        recorder.process.wait(timeout=10)
        path, details = recorder.stop()
        self.assertTrue(details)
        self.assertFalse(path.exists())
        self.assertEqual(recorder.state, "failed")
        original = hashlib.sha256(recorder.video_output.read_bytes()).digest()
        recovered = self.work / "Čaj-recovered.mp4"
        result = subprocess.run([sys.executable, "-X", "utf8", str(Path(screen.__file__)),
                                 "recover", str(recorder.session), "-o", str(recovered), "--print-json"],
                                capture_output=True, encoding="utf-8", timeout=30, creationflags=screen.HIDDEN)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        receipt = json.loads(result.stdout)["results"][0]
        self.assertEqual(receipt["files"], [str(recovered.resolve())])
        self.assertEqual(receipt["recovery"]["recovered"], True)
        self.assertEqual(hashlib.sha256(recorder.video_output.read_bytes()).digest(), original)
        screen.probe(recovered)

    def test_output_created_during_capture_is_preserved(self):
        recorder = self.start("claimed.mp4")
        destination = recorder.output
        destination.write_bytes(b"created by another writer")
        _, details = recorder.stop()
        self.assertTrue(details)
        self.assertEqual(destination.read_bytes(), b"created by another writer")
        self.assertEqual(recorder.state, "failed")


if __name__ == "__main__":
    unittest.main()
