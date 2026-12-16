import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import unittest
from unittest.mock import patch
import uuid
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fixture_paths import test_artifact_path
from recording_recovery import SessionLock, finalize_session, inspect_fragments, save_session


@unittest.skipUnless(shutil.which("ffmpeg") and shutil.which("ffprobe"), "FFmpeg and FFprobe required")
class RetainedRecordingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = test_artifact_path()
        cls.root.mkdir(parents=True)
        cls.fixture = cls.root / "generated.mp4"
        subprocess.run([shutil.which("ffmpeg"), "-hide_banner", "-v", "error", "-nostdin", "-n",
                        "-f", "lavfi", "-i", "testsrc2=size=128x72:rate=15", "-t", "5",
                        "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-sc_threshold", "0",
                        "-pix_fmt", "yuv420p", "-an", "-movflags", "+empty_moov+frag_keyframe+default_base_moof",
                        str(cls.fixture)], check=True, capture_output=True,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        cls.content = cls.fixture.read_bytes()
        cls.boxes = []
        offset = 0
        while offset + 8 <= len(cls.content):
            size, kind = struct.unpack_from(">I4s", cls.content, offset)
            if size == 1:
                size = struct.unpack_from(">Q", cls.content, offset + 8)[0]
            if not size:
                break
            cls.boxes.append((offset, size, kind))
            offset += size
        media = [row for row in cls.boxes if row[2] == b"mdat"]
        assert len(media) == 3, cls.boxes
        third, size, _ = media[2]
        cls.damaged = cls.content[:third + size // 3]
        cls.complete_bytes = media[1][0] + media[1][1]

    def session(self, audio="none", damaged=False):
        directory = self.root / uuid.uuid4().hex
        directory.mkdir()
        (directory / "video.mp4").write_bytes(self.damaged if damaged else self.content)
        output = directory.parent / (directory.name + "-original.mp4")
        save_session(directory, {"version": 1, "video": "video.mp4", "audio": audio,
                                 "output": str(output), "state": "recording"})
        return directory, output

    def wav(self, session, name, seconds=4.5, interrupted=False):
        directory = session / "audio"
        directory.mkdir(exist_ok=True)
        target = directory / (name + ".wav")
        with wave.open(str(target), "wb") as out:
            out.setnchannels(2)
            out.setsampwidth(2)
            out.setframerate(48000)
            block = b"".join(struct.pack("<hh", value, value)
                             for value in (int(9000 * math.sin(index * math.tau * 440 / 48000))
                                           for index in range(round(48000 * seconds))))
            out.writeframes(block)
        if interrupted:
            with target.open("r+b") as stream:
                stream.seek(4)
                stream.write(b"\0" * 4)
                stream.seek(40)
                stream.write(b"\0" * 4)
        return target

    def probe(self, output):
        completed = subprocess.run([shutil.which("ffprobe"), "-v", "error", "-show_streams",
                                    "-of", "json", str(output)], capture_output=True,
                                   check=True, text=True, encoding="utf-8",
                                   creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        return json.loads(completed.stdout)

    def test_partial_fragment_has_only_the_complete_prefix(self):
        session, _ = self.session(damaged=True)
        report = inspect_fragments(session / "video.mp4")
        self.assertEqual(report, {"completed_fragments": 2, "complete_bytes": self.complete_bytes,
                                  "file_bytes": len(self.damaged)})
        self.assertEqual(inspect_fragments(session / "not-yet-created.mp4")["completed_fragments"], 0)
        (session / "empty.mp4").touch()
        self.assertEqual(inspect_fragments(session / "empty.mp4")["complete_bytes"], 0)

    def test_clean_stop_publishes_only_after_full_decode(self):
        session, output = self.session()
        states = []
        with SessionLock(session):
            result = finalize_session(session, on_state=states.append)
        self.assertEqual(states, ["finalizing", "verifying", "publishing", "saved"])
        self.assertEqual(result["files"], [str(output)])
        self.assertAlmostEqual(float(self.probe(output)["streams"][0]["duration"]), 5, places=2)
        self.assertEqual(json.loads((session / "capture.json").read_text())["state"], "saved")

    def test_recovery_keeps_original_and_decodes_complete_units(self):
        session, original_output = self.session(damaged=True)
        source = session / "video.mp4"
        before = hashlib.sha256(source.read_bytes()).digest()
        recovered = session.parent / (session.name + "-recovered.mp4")
        result = finalize_session(session, output=recovered, recovering=True)
        self.assertEqual(hashlib.sha256(source.read_bytes()).digest(), before)
        self.assertFalse(original_output.exists())
        self.assertTrue(result["recovery"]["recovered"])
        self.assertEqual(result["recovery"]["completed_fragments"], 2)
        self.assertAlmostEqual(float(self.probe(recovered)["streams"][0]["duration"]), 4, places=2)

    def test_recovery_repairs_both_wav_headers_in_new_copies(self):
        session, _ = self.session(audio="both", damaged=True)
        originals = [self.wav(session, name, interrupted=True) for name in ("system", "microphone")]
        before = [hashlib.sha256(path.read_bytes()).digest() for path in originals]
        recovered = session.parent / (session.name + "-sound.mp4")
        result = finalize_session(session, recovered, recovering=True)
        self.assertEqual([hashlib.sha256(path.read_bytes()).digest() for path in originals], before)
        streams = self.probe(recovered)["streams"]
        self.assertEqual([stream["codec_type"] for stream in streams], ["video", "audio"])
        self.assertEqual(result["recovery"]["audio_limit_seconds"], 4.5)
        self.assertAlmostEqual(float(streams[0]["duration"]), 4, places=2)

    def test_short_audio_limits_recovered_picture(self):
        session, _ = self.session(audio="microphone", damaged=True)
        self.wav(session, "microphone", seconds=1, interrupted=True)
        recovered = session.parent / (session.name + "-short-sound.mp4")
        finalize_session(session, recovered, recovering=True)
        self.assertLess(float(self.probe(recovered)["streams"][0]["duration"]), 1.1)

    def test_missing_requested_audio_fails_with_retained_inputs(self):
        session, _ = self.session(audio="both", damaged=True)
        self.wav(session, "system", interrupted=True)
        output = session.parent / (session.name + "-missing-sound.mp4")
        with self.assertRaisesRegex(ValueError, "microphone.wav"):
            finalize_session(session, output, recovering=True)
        self.assertFalse(output.exists())
        receipt = json.loads((session / "capture.json").read_text())
        self.assertEqual(receipt["state"], "failed")
        self.assertIn("microphone.wav", receipt["error"])

    def test_active_capture_is_never_recovered(self):
        session, _ = self.session(damaged=True)
        output = session.parent / (session.name + "-busy.mp4")
        with SessionLock(session):
            with self.assertRaisesRegex(RuntimeError, "still in use"):
                finalize_session(session, output, recovering=True)
        self.assertFalse(output.exists())

    def test_existing_or_original_destinations_are_preserved(self):
        session, output = self.session(damaged=True)
        with self.assertRaisesRegex(ValueError, "distinct"):
            finalize_session(session, output, recovering=True)
        output = session.parent / (session.name + "-exists.mp4")
        output.write_bytes(b"existing user's output")
        with self.assertRaises(FileExistsError):
            finalize_session(session, output, recovering=True)
        self.assertEqual(output.read_bytes(), b"existing user's output")

    def test_output_created_during_validation_is_preserved(self):
        session, _ = self.session(damaged=True)
        output = session.parent / (session.name + "-race.mp4")
        install = os.rename if os.name == "nt" else os.link

        def create_destination_first(source, target):
            if Path(target) == output:
                output.write_bytes(b"created while recovery was decoding")
            return install(source, target)

        operation = "recording_recovery.os.rename" if os.name == "nt" else "recording_recovery.os.link"
        with patch(operation, side_effect=create_destination_first):
            with self.assertRaises(FileExistsError):
                finalize_session(session, output, recovering=True)
        self.assertEqual(output.read_bytes(), b"created while recovery was decoding")
        self.assertTrue((session / "video.mp4").is_file())

    def test_no_complete_fragment_does_not_publish(self):
        session, _ = self.session()
        first_fragment = next(row[0] for row in self.boxes if row[2] == b"moof")
        (session / "video.mp4").write_bytes(self.content[:first_fragment])
        output = session.parent / (session.name + "-too-early.mp4")
        with self.assertRaisesRegex(RuntimeError, "No complete"):
            finalize_session(session, output, recovering=True)
        self.assertFalse(output.exists())

    def test_corrupt_interior_is_not_hidden_by_tail_recovery(self):
        session, _ = self.session(damaged=True)
        first_media, size, _ = next(row for row in self.boxes if row[2] == b"mdat")
        with (session / "video.mp4").open("r+b") as stream:
            stream.seek(first_media + 8)
            stream.write(b"\0" * min(5000, size - 8))
        output = session.parent / (session.name + "-corrupt.mp4")
        with self.assertRaises(RuntimeError):
            finalize_session(session, output, recovering=True)
        self.assertFalse(output.exists())

    def test_receipt_write_failure_after_publication_still_reports_verified_output(self):
        session, _ = self.session(damaged=True)
        output = session.parent / (session.name + "-receipt-failure.mp4")
        from recording_recovery import save_session as original_save

        def fail_only_after_install(directory, data):
            if data.get("state") == "saved":
                raise OSError("simulated receipt write failure")
            return original_save(directory, data)

        with patch("recording_recovery.save_session", side_effect=fail_only_after_install):
            result = finalize_session(session, output, recovering=True)
        self.assertEqual(result["status"], "saved")
        self.assertIn("receipt", result["warning"])
        self.assertTrue(output.is_file())

    def test_untrusted_receipt_cannot_read_inputs_outside_session(self):
        session, _ = self.session()
        receipt = json.loads((session / "capture.json").read_text())
        receipt["video"] = "../generated.mp4"
        save_session(session, receipt)
        with self.assertRaisesRegex(ValueError, "escapes"):
            finalize_session(session)


if __name__ == "__main__":
    unittest.main()
