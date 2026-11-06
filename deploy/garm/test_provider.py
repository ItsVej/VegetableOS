"""Exact wrapper protocol, body integrity, retry-later, deadline and cleanup; no VM."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent


class Provider(unittest.TestCase):
    def test_garm_has_no_incus_authority(self):
        container = (ROOT / 'garm.container').read_text()
        self.assertNotIn('/run/incus', container)
        self.assertNotIn('garm-provider-incus', container)
        self.assertNotIn('incus.toml', container)
        self.assertNotIn('fetch garm-provider-incus', (ROOT / 'install.sh').read_text())

    def test_protocol_admit_queue_and_cleanup(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            marker = root / "created"
            payload = json.dumps({
                "repo_url": "https://github.com/ItsVej/private",
                "extra_specs": {"runner_install_template": "# metadata URL and instance token"},
            }).encode()
            (root / 'expected').write_bytes(payload)
            for name, text in {
                "curl": f'''#!/bin/bash
set -eu
body=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --data-binary) body=${{2#@}}; shift ;;
  esac
  shift
done
cmp "$body" "{root}/expected"
if [ "${{RETRY_ONCE:-0}}" = 1 ] && [ ! -e "{root}/retried" ]; then
  touch "{root}/retried"
  printf 429
else
  printf '%s' "${{ADMISSION_STATUS:-200}}"
fi
''',
                "sleep": '#!/bin/sh\n[ "${EXPIRE_WAIT:-0}" = 0 ] || /bin/sleep 1\n',
                "incus": f'#!/bin/sh\ncat > "{marker}"\nprintf \'{{"provider_id":"test-vm"}}\\n\'\n',
            }.items():
                p = root / name
                p.write_text(text)
                p.chmod(0o700)
            script = (ROOT / "provider.sh").read_text()
            for old, new in {
                "/state/admission.lock": str(root / "lock"),
                "/run/bootstrap.": str(root / "bootstrap."),
                "/opt/garm-provider-incus": str(root / "incus"),
                "/opt/veg-garm-runner-provider": str(root / "incus"),
            }.items():
                script = script.replace(old, new)
            wrapper = root / "provider"
            wrapper.write_text(script)
            env = dict(os.environ, PATH=f"{root}:{os.environ['PATH']}", GARM_COMMAND="CreateInstance")
            def invoke(**extra):
                return subprocess.run(["bash", str(wrapper)], input=payload,
                                      env=dict(env, **extra), capture_output=True, timeout=10)
            for extra in [{}, {'RETRY_ONCE': '1'}]:
                good = invoke(**extra)
                self.assertEqual(good.returncode, 0, good.stderr)
                self.assertEqual(marker.read_bytes(), payload)
                self.assertIn(b'"provider_id":"test-vm"', good.stdout)
                marker.unlink()
            self.assertTrue((root / 'retried').exists())
            for command, status in [("CreateInstance", "403"), ("CreateInstance", "503"), ("Start", "200"), ("unknown", "200")]:
                result = invoke(GARM_COMMAND=command, ADMISSION_STATUS=status)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(marker.exists())
            # A sustained 429 must expire without invoking the adapter.
            wrapper.write_text(script.replace("SECONDS + 300", "SECONDS + 1"))
            result = invoke(ADMISSION_STATUS="429", EXPIRE_WAIT="1")
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(marker.exists())
            self.assertEqual(list(root.glob("bootstrap.*")), [])


if __name__ == "__main__":
    unittest.main()
