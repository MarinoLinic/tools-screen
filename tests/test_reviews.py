import argparse
from pathlib import Path
import sys
import unittest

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

    def test_project_names_stay_below_review_root(self):
        args = self.args(project='../../other/project')
        result = reviews.create_review(args, self.no_capture, self.no_probe)
        self.assertTrue(Path(result['bundle']).is_relative_to(Path(args.root)))
        for name in ('..', 'CON', 'NUL', '***'):
            with self.assertRaises(ValueError):
                reviews.project_slug(name)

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


if __name__ == '__main__':
    unittest.main()
