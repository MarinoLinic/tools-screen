"""Owned, opt-in Windows audio capture and final MP4 mux. No network or installs."""
import os
from pathlib import Path
import shutil
import subprocess
import time

HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)
AUDIO_CHOICES = ('none', 'microphone', 'system', 'both')


class AudioCapture:
    def __init__(self, work: Path, mode: str, duration=None):
        self.work, self.mode = work, mode
        self.process = None
        self.log = None
        self.duration = duration

    def prepare(self):
        powershell = shutil.which('powershell')
        if not powershell:
            raise RuntimeError('Windows PowerShell is required for optional WASAPI audio.')
        self.work.mkdir(exist_ok=False)
        self.log = (self.work / 'audio.log').open('wb')
        command = [powershell, '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
                   '-File', str(Path(__file__).with_name('capture_audio.ps1')),
                   '-Work', str(self.work), '-Mode', self.mode, '-Owner', str(os.getpid()),
                   '-Duration', str(self.duration or 0)]
        try:
            self.process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=self.log,
                                            stderr=self.log, creationflags=HIDDEN)
            deadline = time.monotonic() + 20
            while not (self.work / 'ready').exists():
                if self.process.poll() is not None:
                    raise RuntimeError(self.error() or 'Could not open the selected Windows audio device.')
                if time.monotonic() > deadline:
                    raise RuntimeError('Timed out opening Windows audio devices.')
                time.sleep(.05)
        except BaseException:
            self.stop()
            raise

    def error(self):
        path = self.work / 'error.txt'
        return path.read_text(encoding='utf-8-sig').strip() if path.exists() else ''

    def begin(self):
        (self.work / 'start').touch(exist_ok=False)

    def stop(self):
        if self.process is None:
            if self.log:
                self.log.close()
            return ''
        (self.work / 'stop').touch(exist_ok=True)
        forced = False
        try:
            self.process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            forced = True
            subprocess.run(['taskkill', '/PID', str(self.process.pid), '/T', '/F'],
                           capture_output=True, creationflags=HIDDEN, timeout=10)
            self.process.wait(timeout=4)
        finally:
            self.log.close()
        return self.error() or ('Audio capture did not stop cleanly.' if forced or self.process.returncode else '')

    def mux(self, executable, video, output, log):
        inputs = [self.work / f'{name}.wav' for name in ('system', 'microphone')
                  if self.mode in (name, 'both')]
        command = [executable, '-hide_banner', '-loglevel', 'error', '-nostdin', '-n', '-i', str(video)]
        for path in inputs:
            command += ['-i', str(path)]
        # Pad even a completely quiet endpoint, keeping the full video duration.
        filters = ('[1:a][2:a]amix=inputs=2:duration=longest:normalize=1,apad[a]'
                   if len(inputs) == 2 else '[1:a]apad[a]')
        command += ['-filter_complex', filters, '-map', '0:v:0', '-map', '[a]', '-c:v', 'copy',
                    '-c:a', 'aac', '-b:a', '192k', '-shortest', '-movflags', '+faststart', str(output)]
        result = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                stderr=log, creationflags=HIDDEN)
        if result.returncode:
            raise RuntimeError('Could not combine captured audio and video; see the retained recording log.')
