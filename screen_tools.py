from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import argparse
import ctypes
from ctypes import wintypes
from datetime import datetime
import os
import json
import math
import uuid
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import time
import tkinter as tk
from tkinter import filedialog, messagebox, ttk
from recording_audio import AudioCapture, AUDIO_CHOICES
from recording_recovery import SessionLock, save_session, inspect_fragments, finalize_session


APP_DIR = Path(__file__).resolve().parent
DEFAULT_RECORDINGS = APP_DIR / "recordings"
FPS_CHOICES = (15, 24, 30, 60)
HIDDEN = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def enable_dpi_awareness() -> None:
    if os.name == "nt":
        # Coordinates and capture dimensions must use physical pixels.
        try:
            ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
        except (AttributeError, OSError):
            ctypes.windll.user32.SetProcessDPIAware()


def input_options(source: str, fps: int, region: list[int] | None = None) -> list[str]:
    if os.name != "nt":
        raise RuntimeError("Screen capture requires Windows and an interactive desktop.")
    options = ["-f", "gdigrab", "-framerate", str(fps), "-draw_mouse", "1"]
    if region:
        if source != "desktop":
            raise ValueError("--region requires --source desktop.")
        x, y, width, height = region
        u = ctypes.windll.user32
        vx, vy, vw, vh = (u.GetSystemMetrics(i) for i in (76, 77, 78, 79))
        if width <= 0 or height <= 0 or x < vx or y < vy or x + width > vx + vw or y + height > vy + vh:
            raise ValueError("Region must lie inside the virtual desktop and have positive dimensions.")
        options += ["-offset_x", str(x), "-offset_y", str(y), "-video_size", f"{width}x{height}"]
    elif source == "desktop":
        u = ctypes.windll.user32
        options += ["-offset_x", "0", "-offset_y", "0", "-video_size", f"{u.GetSystemMetrics(0)}x{u.GetSystemMetrics(1)}"]
    return options + ["-i", source]


def source_from(args: argparse.Namespace) -> str:
    if args.source == "window":
        if not args.window_title or args.window_title not in visible_window_titles():
            raise ValueError("Choose an exact visible --window-title from the windows command.")
        return f"title={args.window_title}"
    if args.window_title:
        raise ValueError("--window-title requires --source window.")
    return "desktop"


def probe(path: Path) -> dict:
    executable = shutil.which("ffprobe")
    if not executable:
        raise RuntimeError("FFprobe was not found on PATH.")
    result = subprocess.run([executable, "-v", "error", "-show_streams", "-show_format", "-of", "json", str(path)],
                            capture_output=True, encoding="utf-8", errors="replace", timeout=30, creationflags=HIDDEN)
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or "FFprobe could not validate the capture.")
    data = json.loads(result.stdout)
    if not path.is_file() or not path.stat().st_size or not any(x.get("codec_type") == "video" for x in data.get("streams", [])):
        raise RuntimeError("Capture has no valid video/image stream.")
    return data


def emit(args: argparse.Namespace, status: str, files: list[str] | None = None, **extra) -> None:
    result = {"status": status, "files": files or [], **extra}
    if getattr(args, "print_json", False):
        print(json.dumps({"version": "1.0.0", "exit_code": 0 if status != "failed" else 1, "results": [result]}, ensure_ascii=False))
    elif status == "failed":
        print(extra.get("error", "Capture failed"), file=sys.stderr)
    else:
        print(json.dumps(result, ensure_ascii=False, indent=2))


def run_screenshot(args: argparse.Namespace) -> int:
    try:
        output = Path(args.output).expanduser().resolve() if args.output else DEFAULT_RECORDINGS / f"screenshot-{datetime.now():%Y%m%d-%H%M%S-%f}.png"
        if output.suffix.lower() != ".png":
            raise ValueError("Screenshot output must use .png.")
        if output.exists():
            raise FileExistsError(f"Refusing to overwrite: {output}")
        source = source_from(args)
        command = [ffmpeg_executable(), "-hide_banner", "-loglevel", "error", "-nostdin", "-n"] + input_options(source, 1, args.region)
        output.parent.mkdir(parents=True, exist_ok=True)
        result = subprocess.run(command + ["-frames:v", "1", "-update", "1", str(output)], capture_output=True, encoding="utf-8", errors="replace", timeout=30, creationflags=HIDDEN)
        if result.returncode:
            raise RuntimeError(result.stderr.strip() or "Screenshot failed.")
        media = probe(output)
        emit(args, "saved", [str(output)], media=media)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        emit(args, "failed", error=str(exc))
        return 1


def run_doctor(args: argparse.Namespace) -> int:
    ready = os.name == "nt" and bool(shutil.which("ffmpeg")) and bool(shutil.which("ffprobe"))
    emit(args, "ready" if ready else "failed", windows=os.name == "nt", ffmpeg=shutil.which("ffmpeg"), ffprobe=shutil.which("ffprobe"),
         **({} if ready else {"error": "Windows, FFmpeg and FFprobe are required."}))
    return 0 if ready else 1


def run_annotate(args: argparse.Namespace) -> int:
    from media_annotations import annotate_media
    try:
        result = annotate_media(args.input, args.output, args.spec, probe=probe,
                                ffmpeg=ffmpeg_executable())
        emit(args, "saved", [str(Path(args.output).expanduser().resolve())], **result)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        emit(args, "failed", error=str(exc))
        return 1



def visible_window_titles() -> list[str]:
    if os.name != "nt":
        return []

    user32 = ctypes.windll.user32
    titles: list[str] = []
    callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def collect(hwnd: int, _lparam: int) -> bool:
        if not user32.IsWindowVisible(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        if length <= 0:
            return True
        buffer = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buffer, length + 1)
        title = buffer.value.strip()
        if title and title not in titles:
            titles.append(title)
        return True

    callback = callback_type(collect)
    user32.EnumWindows(callback, 0)
    return sorted(titles, key=str.casefold)


def ffmpeg_executable() -> str:
    executable = shutil.which("ffmpeg")
    if not executable:
        raise RuntimeError("FFmpeg was not found on PATH. Install FFmpeg or add ffmpeg.exe to PATH.")
    return executable


class Recorder:
    def __init__(self, executable: str | None = None, on_state=None):
        self.executable = executable or ffmpeg_executable()
        self.on_state = on_state
        self.process: subprocess.Popen[bytes] | None = None
        self.output: Path | None = None
        self.started_at: float | None = None
        self.log = None
        self.log_path: Path | None = None
        self.audio: AudioCapture | None = None
        self.video_output: Path | None = None
        self.session: Path | None = None
        self.session_lock = None
        self.state = "idle"
        self.session_data = {}
        self.result = None

    def set_state(self, state):
        self.state = state
        if self.on_state:
            self.on_state(state)

    def checkpoint(self, state, error=""):
        self.state = state
        self.session_data.update(state=state, error=error)
        save_session(self.session, self.session_data)

    def written_progress(self):
        if self.video_output is None:
            return {"completed_fragments": 0, "complete_bytes": 0, "file_bytes": 0}
        return inspect_fragments(self.video_output)

    def start(self, output: Path, source: str, fps: int = 30, duration: float | None = None, region: list[int] | None = None, audio: str = 'none') -> None:
        if self.process is not None:
            raise RuntimeError("Stop/finalize the previous recording before starting another.")
        if fps not in FPS_CHOICES:
            raise ValueError(f"Frame rate must be one of: {', '.join(map(str, FPS_CHOICES))}.")
        if audio not in AUDIO_CHOICES:
            raise ValueError(f"Audio must be one of: {', '.join(AUDIO_CHOICES)}.")
        if duration is not None and (not math.isfinite(duration) or duration <= 0):
            raise ValueError('Duration must be a positive finite number.')
        if source != "desktop" and not source.startswith("title="):
            raise ValueError("Capture source must be 'desktop' or 'title=<window title>'.")
        if source.startswith("title=") and not source.removeprefix("title=").strip():
            raise ValueError("A window title is required for window capture.")

        output = output.expanduser().resolve()
        if output.suffix.lower() != ".mp4":
            output = output.with_suffix(".mp4")
        if output.exists():
            raise FileExistsError(f"Refusing to overwrite an existing recording: {output}")
        output.parent.mkdir(parents=True, exist_ok=True)
        capture_options = input_options(source, fps, region)
        work = output.parent / ".screen-work"
        work.mkdir(exist_ok=True)
        self.session = work / uuid.uuid4().hex
        self.session.mkdir()
        self.session_lock = SessionLock(self.session)
        self.session_lock.acquire()
        self.audio = AudioCapture(self.session / 'audio', audio, duration) if audio != 'none' else None
        self.video_output = self.session / 'video.mp4'
        self.output = output
        self.result = None
        self.session_data = {"version": 1, "output": str(output), "audio": audio, "video": "video.mp4", "fps": fps}
        try:
            self.checkpoint("preparing")
        except BaseException:
            self.session_lock.release()
            self.session_lock = None
            raise

        command = [
            self.executable,
            "-hide_banner",
            "-loglevel", "error",
            "-nostats",
            "-n",
            *capture_options,
            *(["-t", str(duration)] if duration is not None else []),
            "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v", "libx264",
            "-preset", "veryfast",
            "-crf", "22",
            "-pix_fmt", "yuv420p",
            "-r", str(fps), "-fps_mode", "cfr",
            "-g", str(fps * 2), "-keyint_min", str(fps * 2), "-sc_threshold", "0",
            "-movflags", "+empty_moov+frag_keyframe+default_base_moof",
            "-flush_packets", "1",
            "-an",
            str(self.video_output),
        ]
        self.log_path = self.session / "capture.log"
        creationflags = HIDDEN
        try:
            self.log = self.log_path.open("w+b")
            if self.audio:
                self.audio.prepare()
            self.process = subprocess.Popen(
                command,
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=self.log,
                creationflags=creationflags,
            )
            if self.audio:
                self.audio.begin()
        except BaseException as exc:
            try:
                if self.process is not None:
                    # Release the owned encoder, retaining diagnostics from the failed start.
                    self.stop()
                elif self.audio:
                    self.audio.stop()
            finally:
                if self.log is not None and not self.log.closed:
                    self.log.close()
                if self.session_lock is not None:
                    self.session_lock.release()
                    self.session_lock = None
            self.checkpoint("failed", str(exc))
            raise
        self.started_at = time.monotonic()
        try:
            self.checkpoint("recording")
        except BaseException:
            self.stop()
            raise

        time.sleep(0.5)
        if self.process.poll() not in (None, 0):
            _, details = self.stop()
            raise RuntimeError(details or "FFmpeg exited before recording could start.")

    def stop(self) -> tuple[Path | None, str]:
        process, output = self.process, self.output
        if process is None:
            return output, ""
        self.state = "finalizing"
        details = ""
        try:
            try:
                self.checkpoint("finalizing")
            except OSError as exc:
                details = f"Could not update the recovery record: {exc}"
            if process.poll() is None and process.stdin is not None:
                try:
                    process.stdin.write(b"q\n")
                    process.stdin.flush()
                except (BrokenPipeError, OSError):
                    pass
            try:
                try:
                    process.communicate(timeout=12)
                except subprocess.TimeoutExpired:
                    subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                   capture_output=True, creationflags=HIDDEN, timeout=10)
                    process.communicate(timeout=4)
            finally:
                # The device must be released even when the encoder stop raises.
                audio_error = self.audio.stop() if self.audio else ""
            if self.log is not None and not self.log.closed:
                self.log.seek(0)
                encoder_error = self.log.read().decode("utf-8", errors="replace").strip()
                details = "\n".join(filter(None, (details, encoder_error)))
            if audio_error:
                details = "\n".join(filter(None, (audio_error, details)))
            if process.returncode not in (0, None):
                details = details or f"FFmpeg exited with code {process.returncode}."
            if not details:
                self.result = finalize_session(self.session, on_state=self.set_state,
                                               ffmpeg=self.executable)
                self.state = "saved"
                return output, ""
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
            details = str(exc)
        finally:
            if process.poll() is None:
                try:
                    subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                   capture_output=True, creationflags=HIDDEN, timeout=10)
                    process.communicate(timeout=4)
                except (OSError, subprocess.SubprocessError) as exc:
                    details = f"{details}\nCould not stop the owned encoder: {exc}"
            if details:
                try:
                    self.checkpoint("failed", details)
                except OSError:
                    self.state = "failed"
            if process.poll() is not None:
                self.process = None
                self.output = None
                self.started_at = None
                if self.log is not None and not self.log.closed:
                    self.log.close()
                if self.session_lock is not None:
                    self.session_lock.release()
                    self.session_lock = None
        return output, f"{details}\nRecovery session: {self.session}"

    @property
    def running(self) -> bool:
        video_running = self.process is not None and self.process.poll() is None
        audio_failed = self.audio and self.audio.process and self.audio.process.poll() not in (None, 0)
        return bool(video_running and not audio_failed)


def output_path_from(value: str | None) -> Path:
    if value:
        return Path(value)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    return DEFAULT_RECORDINGS / f"screen-recording-{stamp}.mp4"


def record_capture(output: Path, source: str, fps: int, duration: float | None, region=None, audio='none') -> dict:
    recorder = Recorder()
    try:
        try:
            recorder.start(output, source, fps, duration, region, audio)
            print(f"Recording to {recorder.output} (audio: {audio}). Ctrl+C stops.", file=sys.stderr)
            while recorder.running:
                time.sleep(0.1)
        except KeyboardInterrupt:
            print("Stopping recording...", file=sys.stderr)
        path, details = recorder.stop()
        if details:
            raise RuntimeError(details)
        media = probe(path)
        return {"files": [str(path)], "media": media, "log": str(recorder.log_path),
                "session": str(recorder.session), "state": "saved", "verification": "full_decode",
                **({"warning": recorder.result["warning"]} if recorder.result and recorder.result.get("warning") else {}),
                "settings": {"fps": fps, "audio": audio},
                **({"audio_work": str(recorder.audio.work)} if recorder.audio else {})}
    except BaseException:
        if recorder.process is not None:
            recorder.stop()
        raise


def run_record(args: argparse.Namespace) -> int:
    try:
        result = record_capture(output_path_from(args.output), source_from(args), args.fps, args.duration, args.region, args.audio)
        emit(args, "saved", **result)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        emit(args, "failed", error=str(exc))
        return 1


def run_record_bridge(args: argparse.Namespace) -> int:
    """Run one Recorder session controlled via newline-delimited stdin/stdout JSON."""
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    write_lock = threading.Lock()

    def send(event: str, **payload) -> None:
        with write_lock:
            print(json.dumps({"event": event, **payload}, ensure_ascii=False), flush=True)

    recorder = Recorder(on_state=lambda state: send("state", state=state))
    stop_event = threading.Event()

    def watch_stdin() -> None:
        try:
            while not stop_event.is_set():
                line = sys.stdin.readline()
                if not line:
                    stop_event.set()
                    break
                if line.strip().lower() == "stop":
                    stop_event.set()
                    break
        except OSError:
            stop_event.set()

    try:
        output = output_path_from(args.output)
        source = source_from(args)
        recorder.start(output, source, args.fps, None, args.region, args.audio)
        send(
            "started",
            output=str(recorder.output),
            session=str(recorder.session),
            fps=args.fps,
            audio=args.audio,
        )
        watcher = threading.Thread(target=watch_stdin, name="bridge-stdin", daemon=True)
        watcher.start()
        while recorder.running and not stop_event.wait(0.25):
            elapsed = time.monotonic() - recorder.started_at if recorder.started_at is not None else 0.0
            try:
                fragments = recorder.written_progress()["completed_fragments"]
            except (OSError, ValueError):
                fragments = 0
            send("progress", state="recording", elapsed=round(elapsed, 2), completed_fragments=fragments)
        send("state", state="finalizing")
        path, details = recorder.stop()
        if details:
            send("failed", error=details, session=str(recorder.session) if recorder.session else None)
            return 1
        media = probe(path)
        extra = {}
        if recorder.result and recorder.result.get("warning"):
            extra["warning"] = recorder.result["warning"]
        send(
            "saved",
            files=[str(path)],
            media=media,
            session=str(recorder.session) if recorder.session else None,
            **extra,
        )
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        if recorder.process is not None:
            recorder.stop()
        send("failed", error=str(exc), session=str(recorder.session) if recorder.session else None)
        return 1
    finally:
        stop_event.set()
        if recorder.process is not None:
            recorder.stop()


def run_recover(args: argparse.Namespace) -> int:
    try:
        result = finalize_session(Path(args.session), output=Path(args.output), recovering=True)
        status = result.pop("status", "saved")
        emit(args, status, **result)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        emit(args, "failed", error=str(exc), session=str(Path(args.session).resolve()))
        return 1


def run_review(args: argparse.Namespace) -> int:
    from review_bundle import create_ordered_review, create_review, list_reviews
    try:
        if args.command == "reviews":
            emit(args, "inspected", **list_reviews(args.root, args.project))
        elif args.manifest:
            if (args.project or args.kind or args.title or args.summary or args.video or args.image
                    or args.artifact or args.record_seconds is not None or args.preview_url or args.project_path
                    or args.change or args.check or args.limitation or args.source != "desktop"
                    or args.window_title or args.region or args.fps != 15 or args.audio != "none"):
                raise ValueError("--manifest supplies the review details and uses existing files. Use only --root and --print-json with it.")
            emit(args, "saved", **create_ordered_review(args.manifest, args.root))
        else:
            if not all((args.project, args.kind, args.title, args.summary)):
                raise ValueError("Provide --manifest or all of --project, --kind, --title and --summary.")
            def capture(output, review_args):
                return record_capture(output, source_from(review_args), review_args.fps,
                                      review_args.record_seconds, review_args.region, review_args.audio)
            emit(args, "saved", **create_review(args, capture, probe))
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        emit(args, "failed", error=str(exc))
        return 1


def run_chat_preview(args: argparse.Namespace) -> int:
    from chat_preview import create_chat_preview
    try:
        result = create_chat_preview(args, ffmpeg=ffmpeg_executable(), probe=probe)
        emit(args, **result)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        emit(args, "failed", error=str(exc))
        return 1


def finish_recording(recorder):
    path, details = recorder.stop()
    if path and not details:
        try:
            probe(path)
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
            details = str(error)
    return path, details


def configure_desktop(root):
    root.configure(background="#121922")
    style = ttk.Style(root)
    style.theme_use("clam")
    bg, plate, edge = "#121922", "#1a2532", "#35455a"
    ink, muted = "#f0f4fa", "#b4c2d4"
    style.configure(".", font=("Segoe UI", 10), background=bg, foreground=ink)
    style.configure("TFrame", background=bg)
    style.configure("TLabel", background=bg, foreground=ink)
    style.configure("Hint.TLabel", foreground=muted)
    style.configure("Surface.TFrame", background=plate)
    style.configure("Surface.TLabel", background=plate, foreground=ink)
    style.configure("Time.TLabel", background=plate, foreground=muted, font=("Consolas", 10))
    style.configure("TEntry", fieldbackground=plate, foreground=ink, bordercolor=edge, padding=5)
    style.configure("TCombobox", fieldbackground=plate, arrowcolor=ink, bordercolor=edge, padding=5)
    style.map("TCombobox", fieldbackground=[("readonly", plate), ("disabled", bg)],
              foreground=[("disabled", muted), ("readonly", ink)])
    style.configure("TButton", background=plate, foreground=ink, bordercolor=edge, padding=(10, 6))
    style.map("TButton", background=[("disabled", bg), ("active", edge), ("focus", edge)],
              foreground=[("disabled", muted)])
    style.configure("Record.TButton", background="#71d8ce", foreground="#0b2829", padding=(13, 6))
    style.map("Record.TButton", background=[("disabled", plate), ("active", "#94eadf")],
              foreground=[("disabled", muted)])


class ScreenToolsWindow:
    def __init__(self, root: tk.Tk):
        self.root = root
        self.recorder = Recorder()
        self.recordings_dir = DEFAULT_RECORDINGS
        self.started_at: float | None = None
        self.latest_recording: Path | None = None
        self.hide_for_screen_capture = False
        self.finish_pool = ThreadPoolExecutor(max_workers=1, thread_name_prefix="capture-finish")
        self.finish_job = None
        self.timer_id = None
        self.close_when_finished = False
        self.recovering = False

        configure_desktop(root)
        root.title("Screen Tools")
        if os.name == "nt":
            root.iconbitmap(default=str(APP_DIR / "screen-tools.ico"))
        root.geometry("650x480")
        root.minsize(600, 460)
        root.protocol("WM_DELETE_WINDOW", self.close)

        panel = ttk.Frame(root, padding=18)
        panel.pack(fill="both", expand=True)
        panel.columnconfigure(1, weight=1)

        ttk.Label(panel, text="Screen Tools", font=("Segoe UI", 18, "bold")).grid(
            row=0, column=0, columnspan=3, sticky="w"
        )
        ttk.Label(
            panel,
            text="Choose what to capture and whether to include audio.",
            style="Hint.TLabel", wraplength=590,
        ).grid(row=1, column=0, columnspan=3, sticky="w", pady=(4, 16))

        ttk.Label(panel, text="Capture").grid(row=2, column=0, sticky="w", pady=5)
        self.mode = tk.StringVar(value="Primary screen")
        self.mode_box = ttk.Combobox(
            panel, textvariable=self.mode, values=("Window", "Primary screen"),
            state="readonly", width=20
        )
        self.mode_box.grid(row=2, column=1, sticky="w", pady=5)
        self.mode_box.bind("<<ComboboxSelected>>", self.on_mode_changed)
        self.mode_box.configure(cursor="hand2")

        ttk.Label(panel, text="Window").grid(row=3, column=0, sticky="w", pady=5)
        self.title = tk.StringVar()
        self.title_box = ttk.Combobox(panel, textvariable=self.title, state="readonly")
        self.title_box.grid(row=3, column=1, sticky="ew", pady=5)
        self.refresh_button = ttk.Button(panel, text="Refresh", command=self.refresh_titles, cursor="hand2")
        self.refresh_button.grid(row=3, column=2, sticky="e", padx=(8, 0), pady=5)

        ttk.Label(panel, text="Save folder").grid(row=4, column=0, sticky="w", pady=5)
        self.folder = tk.StringVar(value=str(self.recordings_dir))
        self.folder_entry = ttk.Entry(panel, textvariable=self.folder)
        self.folder_entry.grid(row=4, column=1, sticky="ew", pady=5)
        self.browse_button = ttk.Button(panel, text="Browse...", command=self.browse_folder, cursor="hand2")
        self.browse_button.grid(row=4, column=2, sticky="e", padx=(8, 0), pady=5)

        ttk.Label(panel, text="File name").grid(row=5, column=0, sticky="w", pady=5)
        stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
        self.filename = tk.StringVar(value=f"screen-recording-{stamp}.mp4")
        self.filename_entry = ttk.Entry(panel, textvariable=self.filename)
        self.filename_entry.grid(row=5, column=1, sticky="ew", pady=5)
        self.fps = tk.StringVar(value="30 fps")
        self.fps_box = ttk.Combobox(
            panel, textvariable=self.fps, values=("15 fps", "24 fps", "30 fps", "60 fps"),
            state="readonly", width=10
        )
        self.fps_box.grid(row=5, column=2, sticky="e", padx=(8, 0), pady=5)

        ttk.Label(panel, text="Audio").grid(row=6, column=0, sticky="w", pady=5)
        self.audio = tk.StringVar(value="Off")
        self.audio_box = ttk.Combobox(panel, textvariable=self.audio,
            values=("Off", "Microphone", "Laptop audio", "Microphone + laptop audio"), state="readonly", width=30)
        self.audio_box.grid(row=6, column=1, columnspan=2, sticky="w", pady=5)
        ttk.Separator(panel).grid(row=7, column=0, columnspan=3, sticky="ew", pady=(16, 12))

        feedback = ttk.Frame(panel, style="Surface.TFrame", padding=(12, 9))
        feedback.grid(row=8, column=0, columnspan=3, rowspan=2, sticky="ew")
        self.status = tk.StringVar(value="Ready")
        ttk.Label(feedback, textvariable=self.status, style="Surface.TLabel", font=("Segoe UI", 10, "bold")).pack(side="left")
        self.elapsed = tk.StringVar(value="")
        ttk.Label(feedback, textvariable=self.elapsed, style="Time.TLabel", width=16, anchor="e").pack(side="right")

        controls = ttk.Frame(panel)
        controls.grid(row=10, column=0, columnspan=3, sticky="ew", pady=(18, 6))
        self.record_button = ttk.Button(controls, text="Record", command=self.start_recording, style="Record.TButton")
        self.record_button.pack(side="left")
        self.stop_button = ttk.Button(controls, text="Stop", command=self.stop_recording, state="disabled")
        self.stop_button.pack(side="left", padx=(8, 0))
        self.show_button = ttk.Button(controls, text="Show latest", command=self.show_latest, state="disabled")
        self.show_button.pack(side="left", padx=(20, 0))
        self.recover_button = ttk.Button(controls, text="Recover…", command=self.recover_recording)
        self.recover_button.pack(side="left", padx=(8, 0))
        self.folder_button = ttk.Button(controls, text="Open folder", command=self.open_folder)
        self.folder_button.pack(side="right")

        self.on_mode_changed()

    def refresh_titles(self) -> None:
        titles = visible_window_titles()
        self.title_box["values"] = titles
        if self.title.get() not in titles:
            self.title.set(next((item for item in titles if "Brave" in item or "Chrome" in item), titles[0] if titles else ""))
        if not titles and self.mode.get() == "Window":
            self.status.set("No visible application windows were found.")

    def on_mode_changed(self, _event: object = None) -> None:
        is_window = self.mode.get() == "Window"
        self.title_box.configure(state="readonly" if is_window else "disabled")
        self.refresh_button.configure(state="normal" if is_window else "disabled")
        if is_window:
            self.refresh_titles()

    def browse_folder(self) -> None:
        selected = filedialog.askdirectory(initialdir=self.folder.get() or str(APP_DIR))
        if selected:
            self.folder.set(selected)

    def current_output(self) -> Path:
        filename = self.filename.get().strip()
        if not filename:
            raise ValueError("Enter a file name.")
        name = Path(filename).name
        if Path(name).suffix.lower() != ".mp4":
            name += ".mp4"
        return Path(self.folder.get()).expanduser() / name

    def start_recording(self) -> None:
        if self.recorder.process is not None or self.finish_job:
            return
        hide_for_screen_capture = self.mode.get() == "Primary screen"
        try:
            output = self.current_output()
            if self.mode.get() == "Window":
                title = self.title.get().strip()
                if not title:
                    raise ValueError("Choose a visible window or switch to Primary screen.")
                if title not in visible_window_titles():
                    raise ValueError("That window is no longer visible. Click Refresh and choose it again.")
                source = f"title={title}"
            else:
                source = "desktop"
            fps = int(self.fps.get().split()[0])
            if hide_for_screen_capture:
                self.root.iconify()
                self.root.update_idletasks()
            audio = dict(zip(self.audio_box['values'], AUDIO_CHOICES))[self.audio.get()]
            self.recorder.start(output, source, fps, audio=audio)
        except Exception as exc:
            if hide_for_screen_capture:
                self.root.deiconify()
                self.root.lift()
            messagebox.showerror("Could not start recording", str(exc), parent=self.root)
            return

        self.hide_for_screen_capture = hide_for_screen_capture
        self.recovering = False
        self.recover_button.configure(state="disabled")
        self.latest_recording = self.recorder.output
        self.started_at = self.recorder.started_at
        self.status.set(f"Recording: {self.latest_recording.name}")
        self.record_button.configure(state="disabled")
        self.stop_button.configure(state="normal")
        self.show_button.configure(state="disabled")
        self.folder_button.configure(state="disabled")
        self.title_box.configure(state="disabled")
        self.mode_box.configure(state="disabled")
        self.refresh_button.configure(state="disabled")
        self.browse_button.configure(state="disabled")
        self.filename_entry.configure(state="disabled")
        self.folder_entry.configure(state="disabled")
        self.fps_box.configure(state="disabled")
        self.audio_box.configure(state="disabled")
        self.schedule_tick(250)

    def stop_recording(self) -> None:
        if self.recorder.process is None or self.finish_job:
            return
        self.stop_button.configure(state="disabled")
        self.status.set("Finalizing recording…")
        self.finish_job = self.finish_pool.submit(finish_recording, self.recorder)
        self.schedule_tick(60)

    def recover_recording(self) -> None:
        if self.recorder.process is not None or self.finish_job:
            return
        manifest = filedialog.askopenfilename(
            title="Choose retained capture.json", initialdir=str(Path(self.folder.get()) / ".screen-work"),
            filetypes=(("Capture session", "capture.json"),), parent=self.root)
        if not manifest:
            return
        session = Path(manifest).parent
        output = filedialog.asksaveasfilename(
            title="Save recovered recording", initialdir=self.folder.get(),
            initialfile="recovered-recording.mp4", defaultextension=".mp4",
            filetypes=(("MP4 video", "*.mp4"),), parent=self.root)
        if not output:
            return
        self.recovering = True
        self.recorder.state = "recovering"
        self.status.set("Reading retained recording…")
        self.recover_button.configure(state="disabled")
        self.record_button.configure(state="disabled")
        self.show_button.configure(state="disabled")
        self.folder_button.configure(state="disabled")
        self.finish_job = self.finish_pool.submit(self.finish_recovery, session, Path(output))
        self.schedule_tick(60)

    def finish_recovery(self, session, output):
        result = finalize_session(session, output=output, recovering=True,
                                  on_state=self.recorder.set_state)
        self.recorder.result = result
        return Path(result["files"][0]), ""

    def display_finished_recording(self) -> None:
        job, self.finish_job = self.finish_job, None
        restore_after_stop = self.hide_for_screen_capture
        try:
            path, details = job.result()
        except Exception as error:
            path, details = None, str(error)
        self.hide_for_screen_capture = False
        self.started_at = None
        self.latest_recording = path or self.latest_recording
        if path and not details:
            self.status.set(f"{'Recovered' if self.recovering else 'Saved'}: {path.name}")
            if self.recorder.result and self.recorder.result.get("warning"):
                messagebox.showwarning("Recording saved", self.recorder.result["warning"], parent=self.root)
        elif not details:
            self.status.set("No recording was saved.")
        self.elapsed.set("")
        self.record_button.configure(state="normal")
        self.recover_button.configure(state="normal")
        self.stop_button.configure(state="disabled")
        self.show_button.configure(state="normal" if self.latest_recording and self.latest_recording.exists() else "disabled")
        self.folder_button.configure(state="normal")
        self.mode_box.configure(state="readonly")
        self.on_mode_changed()
        self.refresh_button.configure(state="normal" if self.mode.get() == "Window" else "disabled")
        self.browse_button.configure(state="normal")
        self.filename_entry.configure(state="normal")
        self.folder_entry.configure(state="normal")
        self.fps_box.configure(state="readonly")
        self.audio_box.configure(state="readonly")
        if details:
            action = "Recovery" if self.recovering else "Recording"
            self.status.set(f'{action} failed; diagnostic files retained.')
            messagebox.showerror(f"{action} ended with an error", details, parent=self.root)
        if self.close_when_finished:
            self.destroy()
        elif restore_after_stop:
            self.root.deiconify()
            self.root.lift()

    def show_latest(self) -> None:
        if not self.latest_recording or not self.latest_recording.exists():
            messagebox.showinfo("No recording yet", "Record a screen first, then show it here.", parent=self.root)
            return
        try:
            os.startfile(str(self.latest_recording))
        except OSError as exc:
            messagebox.showerror("Could not open recording", str(exc), parent=self.root)

    def open_folder(self) -> None:
        folder = Path(self.folder.get()).expanduser()
        folder.mkdir(parents=True, exist_ok=True)
        os.startfile(str(folder))

    def schedule_tick(self, delay) -> None:
        if self.timer_id is None:
            self.timer_id = self.root.after(delay, self.tick)

    def tick(self) -> None:
        self.timer_id = None
        if self.finish_job:
            if self.finish_job.done():
                self.display_finished_recording()
            else:
                labels = {"verifying": "Checking audio and video…", "publishing": "Saving verified recording…",
                          "recovering": "Reading retained recording…"}
                self.status.set(labels.get(self.recorder.state, "Finalizing recording…"))
                self.schedule_tick(80)
        elif self.recorder.running and self.started_at is not None:
            seconds = int(time.monotonic() - self.started_at)
            self.elapsed.set(f"Elapsed: {seconds // 60:02d}:{seconds % 60:02d}")
            try:
                chunks = self.recorder.written_progress()["completed_fragments"]
                noun = "segment" if chunks == 1 else "segments"
                self.status.set(f"Recording · {chunks} written {noun}")
            except (OSError, ValueError):
                self.status.set("Recording · recovery data pending")
            self.schedule_tick(250)
        elif self.recorder.process is not None:
            self.stop_recording()

    def destroy(self) -> None:
        if self.timer_id is not None:
            self.root.after_cancel(self.timer_id)
        self.finish_pool.shutdown(wait=False)
        self.root.destroy()

    def close(self) -> None:
        if self.finish_job:
            self.close_when_finished = True
            return
        if self.recorder.process is not None:
            if not messagebox.askyesno("Recording in progress", "Stop the recording and close Screen Tools?", parent=self.root):
                return
            self.close_when_finished = True
            self.stop_recording()
            return
        self.destroy()

def shutterpane_executable() -> Path | None:
    candidates: list[Path] = []
    override = os.environ.get("SHUTTERPANE_EXE")
    if override:
        candidates.append(Path(override).expanduser())
    local_app_data = os.environ.get("LOCALAPPDATA")
    if local_app_data:
        candidates.append(Path(local_app_data) / "Programs" / "Shutterpane" / "Shutterpane.exe")
    candidates.append(APP_DIR / "Shutterpane.exe")
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def launch_shutterpane(*extra_args: str) -> bool:
    exe = shutterpane_executable()
    if exe is None:
        return False
    subprocess.Popen([str(exe), *extra_args], cwd=str(APP_DIR))
    return True


def run_capture() -> int:
    if launch_shutterpane("--capture"):
        return 0
    print(
        "Shutterpane desktop app is not installed yet. Run install-desktop.ps1 first.",
        file=sys.stderr,
    )
    return 1


def run_gui(legacy_tk: bool = False) -> int:
    if not legacy_tk and launch_shutterpane():
        return 0
    try:
        ffmpeg_executable()
    except RuntimeError as exc:
        messagebox.showerror("Screen Tools", str(exc))
        return 1
    root = tk.Tk()
    ScreenToolsWindow(root)
    root.mainloop()
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Save Windows screenshots and screen recordings with optional audio."
    )
    commands = parser.add_subparsers(dest="command")
    gui = commands.add_parser("gui", help="open the Shutterpane desktop app")
    gui.add_argument("--legacy-tk", action="store_true", help="open the fallback Tk recorder window")
    commands.add_parser("capture", help="open the Shutterpane region capture overlay")

    record = commands.add_parser("record", help="record until Ctrl+C or --duration")
    record.add_argument("--source", choices=("desktop", "window"), default="desktop")
    record.add_argument("--window-title", help="exact visible title from the 'windows' command")
    record.add_argument("--output", help="MP4 file path; defaults to this tool's recordings folder")
    record.add_argument("--fps", type=int, choices=FPS_CHOICES, default=30)
    record.add_argument("--audio", choices=AUDIO_CHOICES, default='none', help="optional default-device audio; system is speaker/headphone loopback")
    record.add_argument("--duration", type=float, help="stop automatically after this many seconds")
    record.add_argument("--region", type=int, nargs=4, metavar=("X", "Y", "WIDTH", "HEIGHT"))
    record.add_argument("--print-json", action="store_true")

    bridge = commands.add_parser("record-bridge", help=argparse.SUPPRESS)
    bridge.add_argument("--source", choices=("desktop", "window"), default="desktop")
    bridge.add_argument("--window-title")
    bridge.add_argument("--output")
    bridge.add_argument("--fps", type=int, choices=FPS_CHOICES, default=30)
    bridge.add_argument("--audio", choices=AUDIO_CHOICES, default='none')
    bridge.add_argument("--region", type=int, nargs=4, metavar=("X", "Y", "WIDTH", "HEIGHT"))

    screenshot = commands.add_parser("screenshot", help="save one PNG of the primary display, window or region")
    screenshot.add_argument("--source", choices=("desktop", "window"), default="desktop")
    screenshot.add_argument("--window-title")
    screenshot.add_argument("--region", type=int, nargs=4, metavar=("X", "Y", "WIDTH", "HEIGHT"))
    screenshot.add_argument("--output", help="PNG path; defaults to recordings")
    screenshot.add_argument("--print-json", action="store_true")
    annotate = commands.add_parser("annotate", help="crop, zoom and annotate an existing image or recording")
    annotate.add_argument("input", help="existing local image or video; never modified")
    annotate.add_argument("--spec", required=True, help="JSON crop and annotation instructions; see ANNOTATIONS.md")
    annotate.add_argument("--output", required=True, help="new PNG or MP4; video audio is preserved unless muted in the spec")
    annotate.add_argument("--print-json", action="store_true")
    doctor = commands.add_parser("doctor", help="check capture prerequisites")
    doctor.add_argument("--print-json", action="store_true")

    windows = commands.add_parser("windows", help="list exact titles of visible windows")
    windows.add_argument("--print-json", action="store_true")

    review = commands.add_parser("review", help="create a project handoff with copied evidence or ordered local links")
    review.add_argument("--manifest", help="ordered version 1 JSON review manifest")
    review.add_argument("--project")
    review.add_argument("--kind", choices=("visual", "research", "code", "files"))
    review.add_argument("--title")
    review.add_argument("--summary")
    review.add_argument("--change", action="append", default=[])
    review.add_argument("--check", action="append", default=[])
    review.add_argument("--limitation", action="append", default=[])
    review.add_argument("--preview-url")
    review.add_argument("--project-path")
    review.add_argument("--video", help="existing MP4/WebM from browser or screen capture")
    review.add_argument("--image", action="append", default=[])
    review.add_argument("--artifact", action="append", default=[])
    review.add_argument("--record-seconds", type=float, help="record 0-120 seconds into the bundle")
    review.add_argument("--source", choices=("desktop", "window"), default="desktop")
    review.add_argument("--window-title")
    review.add_argument("--region", type=int, nargs=4, metavar=("X", "Y", "WIDTH", "HEIGHT"))
    review.add_argument("--fps", type=int, choices=FPS_CHOICES, default=15)
    review.add_argument("--audio", choices=AUDIO_CHOICES, default='none')
    review.add_argument("--root", help="override the project-reviews root")
    review.add_argument("--print-json", action="store_true")

    reviews = commands.add_parser("reviews", help="list saved review bundles and their disk usage")
    reviews.add_argument("--project")
    reviews.add_argument("--root")
    reviews.add_argument("--print-json", action="store_true")

    recovery = commands.add_parser("recover", help="recover a retained capture session to a new verified MP4")
    recovery.add_argument("session", help="folder containing capture.json")
    recovery.add_argument("-o", "--output", required=True, help="new .mp4 output, distinct from the original destination")
    recovery.add_argument("--print-json", action="store_true")

    from chat_preview import DEFAULT_MAX_BYTES
    chat = commands.add_parser("chat-preview", help="make one byte-limited attachment from a saved review")
    chat.add_argument("bundle", help="saved review folder or its review.json")
    chat.add_argument("-o", "--output", required=True, help="new .html, .webp or .mp4 file")
    chat.add_argument("--max-bytes", type=int, default=DEFAULT_MAX_BYTES, help="entire payload limit in bytes (default: %(default)s)")
    chat.add_argument("--kind", choices=("image", "video"), help="media for HTML output (default: image)")
    chat.add_argument("--item", type=int, help="1-based ordered review item or copied attachment")
    chat.add_argument("--start", type=float, default=0, help="video start in seconds (default: 0)")
    chat.add_argument("--duration", type=float, default=5, help="video preview length in seconds, up to 12 (default: 5)")
    chat.add_argument("--print-json", action="store_true")

    show = commands.add_parser("show", help="open a recording in the default video player")
    show.add_argument("path", nargs="?", help="recording path; omit to open the newest MP4")
    return parser


def run_show(path_value: str | None) -> int:
    path = Path(path_value).expanduser() if path_value else None
    if path is None:
        candidates = sorted(DEFAULT_RECORDINGS.glob("*.mp4"), key=lambda item: item.stat().st_mtime, reverse=True)
        path = candidates[0] if candidates else None
    if path is None or not path.exists():
        print("No recording was found.", file=sys.stderr)
        return 1
    try:
        os.startfile(str(path))
    except OSError as exc:
        print(str(exc), file=sys.stderr)
        return 1
    print(f"Opened: {path.resolve()}")
    return 0


def main(argv: list[str] | None = None) -> int:
    enable_dpi_awareness()
    parser = build_parser()
    args = parser.parse_args(argv)
    command = args.command or "gui"

    if command in ("review", "reviews"):
        return run_review(args)
    if command == "chat-preview":
        return run_chat_preview(args)

    if command == "recover":
        return run_recover(args)
    if command == "doctor":
        return run_doctor(args)
    if command == "screenshot":
        return run_screenshot(args)
    if command == "annotate":
        return run_annotate(args)
    if command == "windows":
        titles = visible_window_titles()
        if args.print_json:
            emit(args, "inspected", windows=titles)
        else:
            for title in titles:
                print(title)
        return 0
    if command == "show":
        return run_show(args.path)
    if command == "record":
        if args.duration is not None and (not math.isfinite(args.duration) or args.duration <= 0):
            parser.error("--duration must be a positive number of seconds.")
        return run_record(args)
    if command == "record-bridge":
        return run_record_bridge(args)
    if command == "capture":
        return run_capture()
    return run_gui(legacy_tk=getattr(args, "legacy_tk", False))


if __name__ == "__main__":
    raise SystemExit(main())
