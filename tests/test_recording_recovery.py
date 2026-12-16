import hashlib
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import unittest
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

    def test_untrusted_receipt_cannot_read_inputs_outside_session(self):
        session, _ = self.session()
        receipt = json.loads((session / "capture.json").read_text())
        receipt["video"] = "../generated.mp4"
        save_session(session, receipt)
        with self.assertRaisesRegex(ValueError, "escapes"):
            finalize_session(session)


if __name__ == "__main__":
    unittest.main()
