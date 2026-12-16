"""Verify record-bridge JSON-line control using a synthetic FFmpeg test source."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fixture_paths import test_artifact_path
import screen_tools as screen


@unittest.skipUnless(shutil.which("ffmpeg") and shutil.which("ffprobe"), "FFmpeg and FFprobe are required")
class RecordBridgeContracts(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)

    def spawn_bridge(self, output: Path) -> subprocess.Popen[str]:
        script = (
            "import sys; from unittest.mock import patch; "
            "import screen_tools as s; "
            "patch('screen_tools.input_options', return_value=['-re', '-f', 'lavfi', '-i', 'testsrc2=size=160x90:rate=15']).start(); "
            f"raise SystemExit(s.main(['record-bridge', '--fps', '15', '--output', {str(output)!r}]))"
        )
        return subprocess.Popen(
            [sys.executable, "-X", "utf8", "-c", script],
            cwd=str(Path(screen.__file__).resolve().parent),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            creationflags=screen.HIDDEN,
        )

    def test_bridge_streams_events_and_stops_cleanly_on_command(self):
        output = self.work / "Čaj-bridge.mp4"
        proc = self.spawn_bridge(output)
        events = []
        try:
            assert proc.stdout is not None and proc.stdin is not None
            saw_started = False
            while True:
                line = proc.stdout.readline()
                if not line:
                    break
                event = json.loads(line)
                events.append(event)
                if event["event"] == "started":
                    saw_started = True
                if saw_started and event["event"] == "progress":
                    proc.stdin.write("stop\n")
                    proc.stdin.flush()
            code = proc.wait(timeout=30)
            stderr = proc.stderr.read() if proc.stderr else ""
        finally:
            for stream in (proc.stdin, proc.stdout, proc.stderr):
                if stream is not None:
                    try:
                        stream.close()
                    except OSError:
                        pass
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
        self.assertEqual(code, 0, stderr)
        names = [e["event"] for e in events]
        self.assertIn("started", names)
        self.assertIn("progress", names)
        self.assertIn("finalizing", [e.get("state") for e in events if e["event"] == "state"])
        self.assertEqual(events[-1]["event"], "saved")
        self.assertEqual(events[-1]["files"], [str(output.resolve())])
        self.assertTrue(output.is_file())
        screen.probe(output)

    def test_bridge_stops_cleanly_on_stdin_eof(self):
        output = self.work / "eof-bridge.mp4"
        proc = self.spawn_bridge(output)
        events = []
        try:
            assert proc.stdout is not None and proc.stdin is not None
            while True:
                line = proc.stdout.readline()
                if not line:
                    break
                event = json.loads(line)
                events.append(event)
                if event["event"] == "progress":
                    proc.stdin.close()
            code = proc.wait(timeout=30)
        finally:
            for stream in (proc.stdin, proc.stdout, proc.stderr):
                if stream is not None:
                    try:
                        stream.close()
                    except OSError:
                        pass
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
        self.assertEqual(code, 0)
        self.assertEqual(events[-1]["event"], "saved")
        self.assertTrue(output.is_file())


if __name__ == "__main__":
    unittest.main()
