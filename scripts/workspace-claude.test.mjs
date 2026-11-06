import { execFileSync } from "node:child_process";
import test from "node:test";
test("Claude artifact verification rejects tampering and launcher uses only workspace capability", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile, hashlib, os
from unittest.mock import patch
def module(name):
 spec=importlib.util.spec_from_file_location(name,'deploy/workspace-clis/claude-'+name+'.py')
 m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
m=module('install'); launch=module('launch')
assert m.VERSION=='2.1.31' and len(m.SHA256)==64
assert '/2.1.31/linux-x64/claude' in m.URL
with tempfile.TemporaryDirectory() as directory:
 p=pathlib.Path(directory)/'artifact';p.write_bytes(b'fixture')
 with patch.object(m,'SIZE',7),patch.object(m,'SHA256',hashlib.sha256(b'fixture').hexdigest()):
  m.verify(p)
  p.write_bytes(b'tamper!')
  try:m.verify(p)
  except ValueError:pass
  else:raise AssertionError('accepted corrupt artifact')
os.environ['ANTHROPIC_API_KEY']='provider-secret'
os.environ['CLAUDE_CODE_OAUTH_TOKEN']='provider-secret'
env=launch.environment('workspace-capability')
assert env['ANTHROPIC_AUTH_TOKEN']=='workspace-capability'
assert env['ANTHROPIC_BASE_URL']=='http://10.231.0.1:8444'
assert 'provider-secret' not in str(env)
assert env['DISABLE_AUTOUPDATER']=='1'
assert pathlib.Path('templates/ubuntu-26.04/fleet-instructions.py').read_text().find("'claude': 'mcpServers'")>=0
`,
  ]);
});
