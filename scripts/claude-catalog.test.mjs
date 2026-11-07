import { execFileSync } from "node:child_process";
import test from "node:test";

test("Claude inventory order and guest discovery use the served catalog with safe fallback", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, json, http.client, tempfile
from pathlib import Path
from unittest.mock import patch, MagicMock

def load(path):
 spec = importlib.util.spec_from_file_location('fixture', path)
 module = importlib.util.module_from_spec(spec)
 spec.loader.exec_module(module)
 return module

accounts = load('deploy/cliproxyapi/accounts.py')
launch = load('deploy/workspace-clis/claude-launch.py')
pi = load('templates/ubuntu-26.04/pi-launch.py')
ids = ['claude-haiku-4-5-20251001', 'claude-haiku-4-7-20261101', 'claude-opus-4-6', 'claude-sonnet-4-5-20250929',
       'claude-opus-4-7', 'claude-fable-4-5', 'claude-opus-4-5', 'gpt-test', 'claude-Bad']
ordered = accounts.ordered_models(ids)
assert ordered == ['gpt-test', 'claude-opus-4-7', 'claude-haiku-4-7-20261101', 'claude-opus-4-6',
                   'claude-opus-4-5', 'claude-fable-4-5', 'claude-sonnet-4-5-20250929', 'claude-haiku-4-5-20251001']
assert accounts.claude_key('claude-opus-4.10') > accounts.claude_key('claude-opus-4-9')
assert accounts.claude_key('claude-opus-4-7-20261101') > accounts.claude_key('claude-opus-4-7')
assert accounts.claude_key('claude-opus-4-7-20261102') > accounts.claude_key('claude-opus-4-7-20261101')
with tempfile.TemporaryDirectory() as directory:
 root = Path(directory)
 (root / 'broker-key').write_text('a'*64)
 inventory_opener = MagicMock()
 inventory_opener.open.return_value.__enter__.return_value.read.return_value = json.dumps(
  {'data': [{'id': 'gpt-' + str(i)} for i in range(257)]}).encode()
 with patch.object(accounts.urllib.request, 'build_opener', return_value=inventory_opener):
  result = accounts.inventory(root)
  assert result['models_available'] and len(result['models']) == 256
  assert 'gpt-256' not in result['models']


opener = MagicMock()
response = opener.open.return_value.__enter__.return_value
response.read.return_value = json.dumps({'data': [{'id': m} for m in ordered]}).encode()
with patch.object(launch.urllib.request, 'build_opener', return_value=opener):
 models = launch.discover_models('workspace-capability')
 assert models == tuple(ordered[1:])
 env = launch.environment('workspace-capability', models)
 assert env['ANTHROPIC_MODEL'] == 'claude-opus-4-7'
 for tier, model in [('OPUS', 'claude-opus-4-7'), ('SONNET', 'claude-sonnet-4-5-20250929'),
                     ('HAIKU', 'claude-haiku-4-7-20261101'), ('FABLE', 'claude-fable-4-5')]:
  assert env['ANTHROPIC_DEFAULT_' + tier + '_MODEL'] == model
 assert env['CLAUDE_CODE_SUBAGENT_MODEL'] == 'claude-sonnet-4-5-20250929'
 for subset in [('claude-opus-4-7',), ('claude-haiku-4-7-20261101',),
                ('claude-opus-4-7', 'claude-haiku-4-7-20261101')]:
  env = launch.environment('workspace-capability', subset)
  assert env['CLAUDE_CODE_SUBAGENT_MODEL'] == subset[0]
  for tier in ['OPUS', 'SONNET', 'HAIKU', 'FABLE']:
   assert env['ANTHROPIC_DEFAULT_' + tier + '_MODEL'] in subset
 env = launch.environment('workspace-capability', ('claude-opus-4-7', 'claude-haiku-4-7'))
 assert env['ANTHROPIC_DEFAULT_SONNET_MODEL'] == 'claude-haiku-4-7'
 assert env['ANTHROPIC_DEFAULT_FABLE_MODEL'] == 'claude-opus-4-7'
 assert pi.discover_models('workspace-capability') == (pi.MODELS[0], *ordered[1:])
 request = opener.open.call_args.args[0]
 assert request.full_url == 'http://10.231.0.1:8444/v1/models'
 assert request.get_header('Authorization') == 'Bearer workspace-capability'
 for raw in [b'{}', b'not json', b'x'*65537, b'{"data":[]}']:
  response.read.return_value = raw
  assert launch.discover_models('capability') == (launch.MODEL,)
 for error in [OSError('unavailable'), http.client.IncompleteRead(b'partial'), http.client.BadStatusLine('bad')]:
  opener.open.side_effect = error
  assert launch.discover_models('capability') == (launch.MODEL,)
  assert pi.discover_models('capability') == pi.MODELS
 opener.open.reset_mock()
 for token in ['', 'bad token', 'x'*4097]:
  try:
   launch.discover_models(token)
   raise AssertionError('accepted invalid token')
  except ValueError:
   pass
 opener.open.assert_not_called()
`,
  ]);
});
