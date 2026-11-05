import { execFileSync } from "node:child_process";
import { test } from "node:test";
test("account inventory redacts secrets and refuses unsafe stores", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile, json
spec=importlib.util.spec_from_file_location('accounts','deploy/cliproxyapi/accounts.py')
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
with tempfile.TemporaryDirectory() as temporary:
 root=pathlib.Path(temporary); auth=root/'auth'; auth.mkdir(mode=0o700)
 token=auth/'account.json'; token.write_text(json.dumps({'type':'codex','access_token':'SECRET','email':'PRIVATE'})); token.chmod(0o600)
 rows=m.accounts(root)
 assert rows==[{'provider':'codex','name':'ChatGPT account 1','health':'not reported','quota':'not reported'}]
 assert 'SECRET' not in json.dumps(rows) and 'PRIVATE' not in json.dumps(rows)
 token.unlink(); token.symlink_to('/etc/passwd')
 try: m.accounts(root)
 except ValueError: pass
 else: raise AssertionError('followed symlink')
`,
  ]);
});
test("workspace OpenCode only receives broker capability", () => {
  execFileSync("python3", ["templates/ubuntu-26.04/test-opencode.py"]);
});
test("sign-out validates before mutation and removes readiness before stopping", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile, json
from unittest.mock import patch
spec=importlib.util.spec_from_file_location('accounts','deploy/cliproxyapi/accounts.py')
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
with tempfile.TemporaryDirectory() as temporary:
 root=pathlib.Path(temporary); root.chmod(0o700)
 auth=root/'auth'; auth.mkdir(mode=0o700)
 token=auth/'account.json'; token.write_text('{"type":"codex"}'); token.chmod(0o600)
 ready=root/'ready'; ready.touch()
 def stopped(*args, **kwargs):
  assert not ready.exists()
  assert token.exists()
  assert kwargs['timeout']==30
 with patch.object(m.subprocess,'run',side_effect=stopped):
  assert m.remove(root)=={'state':'signed-out'}
 assert list(auth.iterdir())==[]
 auth.rmdir()
 with patch.object(m.subprocess,'run') as stop:
  assert m.remove(root)=={'state':'signed-out'}
  stop.assert_called_once()
 auth.mkdir(mode=0o700); ready.touch()
 (auth/'bad.json.lock').symlink_to('/etc/passwd')
 with patch.object(m.subprocess,'run') as stop:
  try: m.remove(root)
  except ValueError: pass
  else: raise AssertionError('unsafe lock accepted')
  stop.assert_not_called()
 assert ready.exists()
`,
  ]);
});
test("model inventory bounds and filters upstream data", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile, json, io
from unittest.mock import patch
spec=importlib.util.spec_from_file_location('accounts','deploy/cliproxyapi/accounts.py')
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
with tempfile.TemporaryDirectory() as temporary:
 root=pathlib.Path(temporary); (root/'broker-key').write_text('a'*64)
 for raw, expected, available in [(json.dumps({'data':[{'id':'gpt-6.1-sol'},{'id':'bad\\nvalue'},{'id':'x'*129}]}).encode(), ['gpt-6.1-sol'], True), (b'x'*65537, [], False), (b'not-json', [], False)]:
  with patch.object(m.urllib.request,'build_opener') as opener:
   opener.return_value.open.return_value=io.BytesIO(raw)
   value=m.inventory(root)
   assert value['models']==expected, value
   assert value['models_available']==available
`,
  ]);
});
