#!/usr/bin/python3
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('mise_environment', Path(__file__).with_name('mise-environment.py'))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class MiseEnvironment(unittest.TestCase):
    def test_managed_defaults_migrate_without_changing_other_settings(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for relative, legacy in zip(module.FILES, ('MISE_OFFLINE=1', 'MISE_OFFLINE=1', 'export MISE_OFFLINE="1"', 'set -gx MISE_OFFLINE "1"')):
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('KEEP=owner\n' + legacy + '\n# MISE_OFFLINE=1\n')
                path.chmod(0o6750 if relative == module.FILES[0] else 0o640)
            for _ in range(2):
                module.migrate(root)
                for relative in module.FILES:
                    path = root / relative
                    self.assertIn('KEEP=owner\n', path.read_text())
                    self.assertIn('# MISE_OFFLINE=1\n', path.read_text())
                    self.assertIn('0', path.read_text())
                    self.assertEqual(path.stat().st_mode & 0o7777, 0o6750 if relative == module.FILES[0] else 0o640)
            self.assertFalse(list(root.glob('**/.vegetableos-mise-*')))

    def test_missing_and_owner_custom_defaults_are_preserved_and_links_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            module.migrate(root)
            path = root / module.FILES[0]
            path.parent.mkdir(parents=True)
            path.write_text('MISE_OFFLINE=true\n')
            module.migrate(root)
            self.assertEqual(path.read_text(), 'MISE_OFFLINE=true\n')
            target = root / 'owner'
            target.write_text('MISE_OFFLINE=1\n')
            path.unlink()
            path.symlink_to(target)
            with self.assertRaises(ValueError):
                module.migrate(root)
            self.assertEqual(target.read_text(), 'MISE_OFFLINE=1\n')


if __name__ == '__main__':
    unittest.main()
