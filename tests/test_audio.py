import contextlib
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fixture_paths import test_artifact_path
import screen_tools as screen
from recording_audio import AudioCapture


class AudioContracts(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)

    def test_defaults_remain_silent_and_existing_frame_rates(self):
        parser = screen.build_parser()
        args = parser.parse_args(['record'])
        self.assertEqual((args.audio, args.fps), ('none', 30))
        review = parser.parse_args(['review', '--project', 'qa', '--kind', 'visual', '--title', 'QA', '--summary', 'QA'])
        self.assertEqual((review.audio, review.fps), ('none', 15))
        for mode in screen.AUDIO_CHOICES:
            self.assertEqual(parser.parse_args(['record', '--audio', mode]).audio, mode)

    def test_default_recording_never_opens_audio_devices(self):
        recorder = screen.Recorder('ffmpeg')
        process = Mock(); process.poll.return_value = 0; process.communicate.return_value = (None, None); process.returncode = 0
        with patch.object(screen, 'input_options', return_value=[]), patch.object(screen, 'AudioCapture') as audio, patch.object(screen.subprocess, 'Popen', return_value=process), patch.object(screen.time, 'sleep'):
            recorder.start(self.work/'silent.mp4', 'desktop')
            recorder.stop()
        audio.assert_not_called()

    def test_invalid_audio_and_duration_fail_before_devices_open(self):
        for options in ({'audio': 'yes'}, {'duration': float('inf')}, {'duration': 0}):
            with patch.object(screen, 'AudioCapture') as audio, patch.object(screen.subprocess, 'Popen') as spawn:
                with self.assertRaises(ValueError):
                    screen.Recorder('ffmpeg').start(self.work/'bad.mp4', 'desktop', **options)
            audio.assert_not_called(); spawn.assert_not_called()

    def test_encoder_launch_failure_stops_prepared_audio(self):
        with patch.object(screen, 'input_options', return_value=[]), patch.object(screen, 'AudioCapture') as audio, patch.object(screen.subprocess, 'Popen', side_effect=OSError('failed')):
            with self.assertRaises(OSError):
                screen.Recorder('ffmpeg').start(self.work/'failed.mp4', 'desktop', audio='both')
            audio.return_value.stop.assert_called()

    def test_failed_audio_stops_waiting_for_video(self):
        recorder = screen.Recorder('ffmpeg'); recorder.process = Mock(); recorder.process.poll.return_value = None
        recorder.audio = Mock(); recorder.audio.process.poll.return_value = 1
        self.assertFalse(recorder.running)

    def test_ended_video_must_be_finalized_before_restarting(self):
        recorder = screen.Recorder('ffmpeg')
        recorder.process = Mock(); recorder.process.poll.return_value = 0
        with patch.object(screen, 'AudioCapture') as audio:
            with self.assertRaises(RuntimeError):
                recorder.start(self.work/'new.mp4', 'desktop', audio='system')
        audio.assert_not_called()

    def test_audio_failure_is_not_reported_saved(self):
        args = screen.build_parser().parse_args(['record', '--audio', 'both', '--output', str(self.work/'out.mp4'), '--print-json'])
        output = io.StringIO()
        with patch.object(screen, 'record_capture', side_effect=RuntimeError('microphone unavailable')), contextlib.redirect_stdout(output):
            self.assertEqual(screen.run_record(args), 1)
        result = json.loads(output.getvalue())['results'][0]
        self.assertEqual(result['files'], [])
        self.assertEqual(result['status'], 'failed')

    def test_mux_preserves_video_and_maps_requested_inputs(self):
        for mode, inputs in [('system', 2), ('microphone', 2), ('both', 3)]:
            with patch('recording_audio.subprocess.run', return_value=Mock(returncode=0)) as run:
                AudioCapture(self.work, mode).mux('ffmpeg', self.work/'video.mp4', self.work/'out.mp4', None)
                command = run.call_args.args[0]
                self.assertEqual(command.count('-i'), inputs)
                self.assertIn('-n', command)
                self.assertEqual(command[command.index('-c:v')+1], 'copy')
                self.assertIn('amix=', command[command.index('-filter_complex')+1]) if mode == 'both' else None


if __name__ == '__main__':
    unittest.main()
