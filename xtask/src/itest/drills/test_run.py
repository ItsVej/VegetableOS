"""Evidence parser regression controls: exit zero alone never proves a drill."""
import unittest
import tempfile
import subprocess
from pathlib import Path
from contextlib import redirect_stderr
from io import StringIO
import run


class EvidenceTests(unittest.TestCase):
    def test_rust_zero_matches_ignored_and_wrong_selector_fail(self):
        step = run.rust('veg-node', 'probe', 'positive then negative')
        for code, output in [(1, 'test probe ... ok'), (0, '0 passed; 0 failed'),
                             (0, 'test other ... ok'),
                             (0, 'test probe ... ok\n1 passed; 0 failed; 1 ignored')]:
            with self.assertRaises(ValueError):
                run.validate(step, code, output)
        self.assertEqual(run.validate(step, 0, 'test probe ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored'), ['probe'])
        self.assertEqual(run.validate(step, 0, 'test probe ... \nrunning 1 test\nok\ntest result: ok. 1 passed; 0 failed; 0 ignored'), ['probe'])

    def test_provenance_dirty_guard_and_fingerprints(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def git(*args):
                return subprocess.check_output(['git', *args], cwd=root, stderr=subprocess.DEVNULL)
            git('init')
            (root / 'source').write_text('source')
            for name in ('xtask/src/itest/drills/mod.rs', 'xtask/itest/egress.sh'):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('probe')
            git('add', '.')
            git('-c', 'user.name=Test', '-c', 'user.email=test@example.org', 'commit', '-m', 'fixture')
            clean = run.provenance(root, False)
            self.assertFalse(clean['dirty'])
            self.assertEqual(len(clean['files_sha256']), 2)
            out = root / 'reviews/p9'
            out.mkdir(parents=True)
            (out / 'drills-results.json').write_text('{}')
            self.assertFalse(run.provenance(root, False)['dirty'])
            (root / 'source').write_text('changed')
            with self.assertRaises(ValueError):
                run.provenance(root, False)
            warning = StringIO()
            with redirect_stderr(warning):
                self.assertTrue(run.provenance(root, True)['dirty'])
            self.assertIn('WARNING', warning.getvalue())

    def test_render_both_modes(self):
        for mode in ('hermetic', 'live'):
            report = dict(revision='abc', mode=mode, complete=True, plan=run.INVENTORY,
                          drills=[dict(id=d['id'], hermetic='PASS' if d['hermetic'] else 'no hermetic probe',
                                       live=('PASS' if mode == 'live' else 'pending live run') if d['live'] else 'no live probe')
                                  for d in run.INVENTORY])
            text = run.render(report)
            self.assertIn(f"Mode: `{mode}`", text)
            self.assertIn(f"`cargo xtask itest drills-all{' --hermetic' if mode == 'hermetic' else ''}`", text)
            self.assertIn('| workflow-escalation | PASS | no live probe |', text)
            self.assertIn(f"| disk-full | no hermetic probe | {'PASS' if mode == 'live' else 'pending live run'} |", text)
        self.assertNotEqual(run.result_names('live'), run.result_names('hermetic'))

    def test_exact_test_name(self):
        step = run.rust('veg-node', 'probe', 'control')
        with self.assertRaises(ValueError):
            run.validate(step, 0, 'test module::wrong_probe ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored')

    def test_live_requires_every_marker(self):
        step = run.suite('restore', ['CONTROL PASS', 'HASH PASS', 'COMPLETE'])
        self.assertEqual(len(run.validate(step, 0, 'CONTROL PASS\nHASH PASS\nCOMPLETE')), 3)
        for text in ['HASH PASS\nCOMPLETE', 'CONTROL PASS\nCOMPLETE', 'CONTROL PASS\nHASH PASS']:
            with self.assertRaises(ValueError):
                run.validate(step, 0, text)

    def test_inventory_and_restore_count(self):
        self.assertEqual(len({d['id'] for d in run.INVENTORY}), 12)
        self.assertEqual(len(next(d for d in run.INVENTORY if d['id'] == 'restore')['live']), 10)
        for drill in run.INVENTORY:
            self.assertTrue(drill['hermetic'] or drill['live'])
            for step in drill['hermetic'] + drill['live']:
                self.assertTrue(step['control'])


if __name__ == '__main__':
    unittest.main()
