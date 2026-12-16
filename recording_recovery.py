"""Retained recorder sessions and verified publication of captured media."""

from contextlib import nullcontext
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import uuid

from recording_audio import AUDIO_CHOICES, AudioCapture, HIDDEN


class SessionLock:
    """One recorder or recovery operation owns a session at a time."""

    def __init__(self, directory):
        self.directory = Path(directory).resolve()
        self.stream = None

    def acquire(self):
        if self.stream is not None:
            raise RuntimeError("The recording session lock is already held.")
        self.directory.mkdir(parents=True, exist_ok=True)
        stream = (self.directory / "capture.lock").open("a+b")
        try:
            stream.seek(0, os.SEEK_END)
            if stream.tell() == 0:
                stream.write(b"\0")
                stream.flush()
            stream.seek(0)
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as error:
            stream.close()
            raise RuntimeError(f"This recording is still in use: {self.directory}") from error
        self.stream = stream
        return self

    def release(self):
        if self.stream is None:
            return
        stream, self.stream = self.stream, None
        try:
            stream.seek(0)
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                import fcntl
                fcntl.flock(stream.fileno(), fcntl.LOCK_UN)
        finally:
            stream.close()

    def __enter__(self):
        return self.acquire()

    def __exit__(self, *_error):
        self.release()


def save_session(directory, data):
    """Atomically replace only the recorder-owned session receipt."""
    directory = Path(directory).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    receipt = directory / "capture.json"
    if receipt.is_symlink():
        raise ValueError(f"Recording receipt must be an ordinary file: {receipt}")
    temporary = directory / f"capture-{uuid.uuid4().hex}.tmp"
    with temporary.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(data, stream, indent=2, ensure_ascii=False)
        stream.write("\n")
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temporary, receipt)


def inspect_fragments(path):
    """Find complete top-level fragment pairs without loading media into memory.

    This identifies a structural prefix. A decoder must still verify its samples.
    """
    path = Path(path)
    result = {"completed_fragments": 0, "complete_bytes": 0, "file_bytes": 0}
    try:
        stream = path.open("rb")
    except FileNotFoundError:
        return result
    with stream:
        size = os.fstat(stream.fileno()).st_size
        result["file_bytes"] = size
        offset = 0
        initialized = False
        file_type = False
        pending_fragment = False
        while offset + 8 <= size:
            stream.seek(offset)
            header = stream.read(8)
            length, kind = struct.unpack(">I4s", header)
            header_size = 8
            if length == 1:
                extension = stream.read(8)
                if len(extension) != 8:
                    break
                length = struct.unpack(">Q", extension)[0]
                header_size = 16
            # An open-ended box cannot certify a complete live fragment.
            if length < header_size or offset + length > size:
                break
            if kind == b"ftyp":
                if file_type or initialized or pending_fragment:
                    break
                file_type = True
            elif kind == b"moov":
                if not file_type or initialized or pending_fragment:
                    break
                initialized = True
            elif kind == b"moof":
                if not initialized or pending_fragment:
                    break
                pending_fragment = True
            elif kind == b"mdat":
                if not initialized or not pending_fragment:
                    break
                result["completed_fragments"] += 1
                result["complete_bytes"] = offset + length
                pending_fragment = False
            elif pending_fragment:
                # The recorder writes one media box immediately after each moof.
                break
            offset += length
    return result


def _session_file(directory, name):
    if not isinstance(name, str) or not name or Path(name).is_absolute():
        raise ValueError("Recording input paths must be relative to the session.")
    candidate = (directory / name).resolve()
    if not candidate.is_relative_to(directory):
        raise ValueError(f"Recording input escapes the session: {name}")
    if not candidate.is_file():
        raise ValueError(f"Retained recording input is missing: {candidate}")
    return candidate


def _executable(name):
    value = shutil.which(name)
    if not value:
        raise RuntimeError(f"{name} was not found on PATH.")
    return value


def _run(command, log):
    with log.open("wb") as errors:
        process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=errors, creationflags=HIDDEN)
        try:
            code = process.wait()
        except BaseException:
            if process.poll() is None:
                if os.name == "nt":
                    subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                   creationflags=HIDDEN, timeout=10)
                else:
                    process.terminate()
                process.wait(timeout=10)
            raise
    if code or log.stat().st_size:
        raise RuntimeError(f"Media processing failed. Diagnostic log retained at {log}")


def _copy_prefix(source, target, size):
    with source.open("rb") as reader, target.open("xb") as writer:
        remaining = size
        while remaining:
            block = reader.read(min(1024 * 1024, remaining))
            if not block:
                raise RuntimeError(f"Recording changed during recovery: {source}")
            writer.write(block)
            remaining -= len(block)


def _repair_capture_wav(source, target):
    """Repair the recorder's fixed PCM header in a separate retained copy."""
    with source.open("rb") as stream:
        header = stream.read(44)
    if len(header) != 44 or header[:4] != b"RIFF" or header[8:16] != b"WAVEfmt " or header[36:40] != b"data":
        raise RuntimeError(f"Cannot repair this WAV layout. Original retained at {source}")
    fmt_size, tag, channels, rate, byte_rate, alignment, bits = struct.unpack("<IHHIIHH", header[16:36])
    if (fmt_size, tag, channels, rate, byte_rate, alignment, bits) != (16, 1, 2, 48000, 192000, 4, 16):
        raise RuntimeError(f"Cannot repair this WAV format. Original retained at {source}")
    available = source.stat().st_size - 44
    available -= available % alignment
    if available <= 0 or available > 0xFFFFFFFF - 36:
        raise RuntimeError(f"Requested audio has no complete PCM frames: {source}")
    _copy_prefix(source, target, 44 + available)
    with target.open("r+b") as stream:
        stream.seek(4)
        stream.write(struct.pack("<I", 36 + available))
        stream.seek(40)
        stream.write(struct.pack("<I", available))
    return available / byte_rate


def _probe(path, expect_audio):
    process = subprocess.run([_executable("ffprobe"), "-v", "error", "-show_streams", "-show_format",
                              "-of", "json", str(path)], capture_output=True, encoding="utf-8",
                             errors="replace", creationflags=HIDDEN, timeout=60)
    if process.returncode:
        raise RuntimeError(f"Cannot read media. Original and work files retained at {path.parent}")
    info = json.loads(process.stdout)
    streams = info.get("streams", [])
    video = [stream for stream in streams if stream.get("codec_type") == "video"]
    audio = [stream for stream in streams if stream.get("codec_type") == "audio"]
    if not video or (expect_audio and not audio):
        raise RuntimeError("Completed recording is missing requested video or audio.")
    for stream in video + audio:
        try:
            duration = float(stream.get("duration", 0))
        except (ValueError, TypeError):
            duration = 0
        if not math.isfinite(duration) or duration <= 0:
            raise RuntimeError("Completed recording contains an empty video or audio track.")
    return info


def finalize_session(directory, output=None, recovering=False, on_state=None, ffmpeg=None):
    """Verify a closed capture, then publish a new output without clobbering.

    Recorder holds SessionLock during clean finalization. A recovery invocation
    acquires the same lock here and requires an explicit new output name.
    """
    directory = Path(directory).expanduser().resolve()
    with SessionLock(directory) if recovering else nullcontext():
        data = json.loads((directory / "capture.json").read_text(encoding="utf-8"))
        if data.get("version") != 1 or data.get("audio") not in AUDIO_CHOICES:
            raise ValueError("Unsupported recording session receipt.")
        if recovering and output is None:
            raise ValueError("Choose a new output for the recovered recording.")
        destination = Path(output or data["output"]).expanduser().resolve()
        original_destination = Path(data["output"]).expanduser().resolve()
        if recovering and destination == original_destination:
            raise ValueError("Choose a recovered output distinct from the original recording destination.")
        if destination.suffix.lower() != ".mp4":
            raise ValueError("Recording output must use .mp4.")
        if destination.exists():
            raise FileExistsError(f"Refusing to overwrite an existing output: {destination}")
        video = _session_file(directory, data.get("video", "video.mp4"))
        if destination == video:
            raise ValueError("Output must be separate from the retained input.")
        executable = ffmpeg or _executable("ffmpeg")
        work = directory / ("recovery-" + uuid.uuid4().hex)
        work.mkdir()
        audio_mode = data["audio"]

        def state(value, **extra):
            data.update(state=value, **extra)
            save_session(directory, data)
            if on_state:
                on_state(value)

        try:
            state("finalizing", error="")
            summary = inspect_fragments(video)
            audio_work = directory / data.get("audio_directory", "audio")
            trim_seconds = None
            if recovering:
                if not summary["completed_fragments"]:
                    raise RuntimeError(f"No complete video fragments are available yet. Original retained at {video}")
                prefix = work / "video-prefix.mp4"
                _copy_prefix(video, prefix, summary["complete_bytes"])
                video = prefix
                if audio_mode != "none":
                    audio_work = work / "audio"
                    audio_work.mkdir()
                    durations = []
                    for endpoint in ("system", "microphone"):
                        if audio_mode in (endpoint, "both"):
                            name = str(Path(data.get("audio_directory", "audio")) / f"{endpoint}.wav")
                            original_audio = _session_file(directory, name)
                            durations.append(_repair_capture_wav(original_audio, audio_work / f"{endpoint}.wav"))
                    trim_seconds = min(durations)
            elif audio_mode != "none":
                # Reject missing audio before FFmpeg can create a video-only result.
                for endpoint in ("system", "microphone"):
                    if audio_mode in (endpoint, "both"):
                        name = str(Path(data.get("audio_directory", "audio")) / f"{endpoint}.wav")
                        _session_file(directory, name)

            # Validate the chosen source before a copy remux can drop bad packets.
            _run([executable, "-hide_banner", "-v", "error", "-xerror", "-err_detect", "explode",
                  "-nostdin", "-i", str(video), "-map", "0:v", "-f", "null", "-"],
                 work / "source-decode.log")

            if trim_seconds is not None:
                bounded_video = work / "video-with-audio-boundary.mp4"
                _run([executable, "-hide_banner", "-v", "error", "-nostdin", "-n", "-i", str(video),
                      "-map", "0:v:0", "-c:v", "copy", "-an", "-t", str(trim_seconds), str(bounded_video)],
                     work / "video-boundary.log")
                video = bounded_video

            staged = work / "complete.mp4"
            log = work / "finalize.log"
            if audio_mode == "none":
                _run([executable, "-hide_banner", "-v", "error", "-nostdin", "-n", "-i", str(video),
                      "-map", "0:v:0", "-an", "-c:v", "copy", "-movflags", "+faststart", str(staged)], log)
            else:
                with log.open("wb") as errors:
                    AudioCapture(audio_work, audio_mode).mux(executable, video, staged, errors)
                if log.stat().st_size:
                    raise RuntimeError(f"Audio mux reported an error. See {log}")
            state("verifying")
            info = _probe(staged, audio_mode != "none")
            decode_log = work / "decode.log"
            _run([executable, "-hide_banner", "-v", "error", "-xerror", "-err_detect", "explode",
                  "-nostdin", "-i", str(staged), "-map", "0:v", "-map", "0:a?", "-f", "null", "-"], decode_log)
            if decode_log.stat().st_size:
                raise RuntimeError(f"Recording decode reported an error. See {decode_log}")
            state("publishing")
            destination.parent.mkdir(parents=True, exist_ok=True)
            pending = destination.with_name(f".{destination.name}.{uuid.uuid4().hex}.partial")
            with staged.open("rb") as source, pending.open("xb") as target:
                shutil.copyfileobj(source, target, 1024 * 1024)
                target.flush()
                os.fsync(target.fileno())
            if os.name == "nt":
                os.rename(pending, destination)
            else:
                os.link(pending, destination)
            info.setdefault("format", {})["filename"] = str(destination)
            warning = None
            try:
                state("saved", published_output=str(destination), error="")
            except OSError as error:
                # Publication already succeeded. Report the verified file even if its receipt cannot be updated.
                warning = f"The verified recording was saved at {destination}, but its session receipt could not be updated: {error}"
                if on_state:
                    on_state("saved")
            return {"status": "saved", "files": [str(destination)], "media": info,
                    "log": str(log), "recovery": {**summary, "recovered": recovering,
                    "audio_limit_seconds": trim_seconds}, "session": str(directory),
                    **({"warning": warning} if warning else {})}
        except BaseException as error:
            state("failed", error=str(error))
            raise
