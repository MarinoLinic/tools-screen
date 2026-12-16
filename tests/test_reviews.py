import argparse
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fixture_paths import test_artifact_path
import review_bundle as reviews


class ReviewBundles(unittest.TestCase):
    def setUp(self):
        self.work = test_artifact_path()
        self.work.mkdir(parents=True)

    def args(self, **changes):
        values = dict(project='Example project', kind='research', title='Retained sources',
                      summary='Saved the available sources; content review remains pending.',
                      record_seconds=None, video=None, image=[], artifact=[], preview_url=None,
                      project_path=None, root=str(self.work/'reviews'), change=['Added source metadata.'],
                      check=['File signatures inspected.'], limitation=['Content review is pending.'])
        values.update(changes)
        return argparse.Namespace(**values)

    def no_capture(self, *args):
        raise AssertionError('Nonvisual work must not record the desktop.')

    def no_probe(self, *args):
        raise AssertionError('Text artifacts do not require media tooling.')

    def test_research_bundle_preserves_sources_and_is_discoverable(self):
        source = self.work/'source ledger.md'
        source.write_text('retained source evidence', encoding='utf-8')
        args = self.args(artifact=[str(source)])
        first = reviews.create_review(args, self.no_capture, self.no_probe)
        second = reviews.create_review(args, self.no_capture, self.no_probe)
        self.assertNotEqual(first['bundle'], second['bundle'])
        self.assertEqual(source.read_text(), 'retained source evidence')
        data = json.loads((Path(first['bundle'])/'review.json').read_text())
        copied = Path(first['bundle'])/data['attachments'][0]['name']
        self.assertEqual(copied.read_bytes(), source.read_bytes())
        self.assertTrue((Path(first['bundle'])/'index.html').is_file())
        found = reviews.list_reviews(args.root, args.project)['reviews']
        self.assertEqual(len(found), 2)
        self.assertTrue(all(item['bytes'] > 0 for item in found))

    def test_project_names_stay_below_review_root(self):
        args = self.args(project='../../other/project')
        result = reviews.create_review(args, self.no_capture, self.no_probe)
        self.assertTrue(Path(result['bundle']).is_relative_to(Path(args.root)))
        for name in ('..', 'CON', 'NUL', '***'):
            with self.assertRaises(ValueError):
                reviews.project_slug(name)

    def test_visual_requires_real_evidence_or_explicit_fallback(self):
        with self.assertRaises(ValueError):
            reviews.validate_args(self.args(kind='visual'))
        image = self.work/'still.png'
        image.write_bytes(b'fixture')
        with self.assertRaises(ValueError):
            reviews.validate_args(self.args(kind='visual', image=[str(image)], limitation=[]))
        reviews.validate_args(self.args(kind='visual', image=[str(image)], limitation=['Recorder unavailable.']))

    def test_bad_or_missing_video_fails_without_creating_bundle(self):
        video = self.work/'bad.mp4'
        video.write_bytes(b'invalid media')
        def reject(path):
            raise RuntimeError('No video stream')
        with self.assertRaises(RuntimeError):
            reviews.create_review(self.args(kind='visual', video=str(video)), self.no_capture, reject)
        self.assertFalse((self.work/'reviews').exists())
        with self.assertRaises(ValueError):
            reviews.validate_args(self.args(video=str(self.work/'missing.mp4')))

    def test_recording_is_bounded_and_not_mixed_with_import(self):
        for duration in (0, -1, float('nan'), float('inf'), 121):
            with self.assertRaises(ValueError):
                reviews.validate_args(self.args(kind='visual', record_seconds=duration))
        with self.assertRaises(ValueError):
            reviews.validate_args(self.args(record_seconds=2))
        with self.assertRaises(ValueError):
            reviews.validate_args(self.args(kind='visual', record_seconds=2, video='any.mp4'))

    def test_html_escapes_authored_and_filename_content(self):
        source = self.work/'evidence.txt'
        source.write_text('evidence')
        result = reviews.create_review(self.args(title='<script>alert(1)</script>', artifact=[str(source)]), self.no_capture, self.no_probe)
        html = (Path(result['bundle'])/'index.html').read_text()
        self.assertNotIn('<script>', html)
        self.assertIn('&lt;script&gt;', html)
        for url in ('javascript:alert(1)', 'https://user:password@example.com'):
            with self.assertRaises(ValueError):
                reviews.validate_args(self.args(preview_url=url))

    def test_partial_folder_does_not_break_listing(self):
        folder = self.work/'reviews/partial/incomplete'
        folder.mkdir(parents=True)
        (folder/'review.json').write_text('{')
        self.assertEqual(reviews.list_reviews(str(self.work/'reviews'))['reviews'], [])

    def test_home_relative_attachment_is_copied(self):
        home_temp = TemporaryDirectory(prefix='screen-home-test-', dir=Path.home())
        self.addCleanup(home_temp.cleanup)
        source = Path(home_temp.name) / 'evidence.txt'
        source.write_text('preserve me')
        relative = '~/' + source.relative_to(Path.home()).as_posix()
        result = reviews.create_review(self.args(artifact=[relative]), self.no_capture, self.no_probe)
        self.assertEqual((Path(result['bundle']) / 'artifact-01.txt').read_text(), 'preserve me')

    def test_failed_report_is_not_published(self):
        with patch.object(reviews,'html_report',side_effect=OSError('Disk write failed')):
            with self.assertRaises(OSError):
                reviews.create_review(self.args(),self.no_capture,self.no_probe)
        self.assertEqual(reviews.list_reviews(str(self.work/'reviews'))['reviews'],[])

    def test_ordered_manifest_keeps_the_pair_and_links_to_originals(self):
        source = self.work/'notes.txt'
        source.write_text('verification notes', encoding='utf-8')
        for name in ('earlier.png', 'current.png'):
            (self.work/name).write_bytes(b'local evidence')
        manifest = self.work/'review-input.json'
        manifest.write_text(json.dumps({
            'version': 1, 'project': 'sample', 'title': 'Evidence', 'summary': 'Two revisions.',
            'items': [
                {'kind': 'artifact', 'label': 'Notes', 'path': 'notes.txt'},
                {'kind': 'image', 'label': 'Earlier & current', 'before': 'earlier.png',
                 'after': 'current.png', 'preview': False},
            ],
        }), encoding='utf-8')
        result = reviews.create_ordered_review(manifest, self.work/'reviews')
        bundle = Path(result['bundle'])
        self.assertEqual(sorted(file.name for file in bundle.iterdir()), ['index.html', 'review.json', 'review.md'])
        data = json.loads((bundle/'review.json').read_text(encoding='utf-8'))
        self.assertEqual([item['label'] for item in data['items']], ['Notes', 'Earlier & current'])
        self.assertEqual([item['role'] for item in data['items'][1]['sources']], ['before', 'after'])
        self.assertEqual(data['items'][0]['sources'][0]['uri'], source.as_uri())
        self.assertIn('Earlier &amp; current', (bundle/'index.html').read_text(encoding='utf-8'))
        self.assertEqual(len(reviews.list_reviews(self.work/'reviews', 'sample')['reviews']), 1)


if __name__ == '__main__':
    unittest.main()
