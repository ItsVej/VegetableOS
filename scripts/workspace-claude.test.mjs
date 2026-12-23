import { execFileSync } from "node:child_process";
import test from "node:test";
test("Claude launcher uses only the workspace capability and leaves native updates on", () => {
  const script = `
import importlib.util, pathlib, tempfile, hashlib, os
from unittest.mock import patch
spec=importlib.util.spec_from_file_location('launch','deploy/workspace-clis/claude-launch.py')
launch=importlib.util.module_from_spec(spec);spec.loader.exec_module(launch)
os.environ['ANTHROPIC_API_KEY']='provider-secret'
os.environ['CLAUDE_CODE_OAUTH_TOKEN']='provider-secret'
env=launch.environment('workspace-capability')
assert env['ANTHROPIC_AUTH_TOKEN']=='workspace-capability'
assert env['ANTHROPIC_BASE_URL']=='http://10.231.0.1:8444'
assert 'provider-secret' not in str(env)
for key in ['DISABLE_AUTOUPDATER','DISABLE_UPDATES','CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC']:
 assert key not in env
for key in ['CLAUDE_CODE_DISABLE_AUTO_MEMORY','CLAUDE_CODE_SUBAGENT_MODEL_FORCE']:
 assert env[key]=='1'
assert 'CLAUDE_CODE_MAX_OUTPUT_TOKENS' not in env and 'MAX_THINKING_TOKENS' not in env
assert env['NO_PROXY']==env['no_proxy']=='10.231.0.1,127.0.0.1,localhost'
import re
broker_model=re.search(r'pub const CLAUDE_MODEL: &str = "([^"]+)"',pathlib.Path('crates/veg-common/src/lib.rs').read_text()).group(1)
for key in ['ANTHROPIC_MODEL','ANTHROPIC_DEFAULT_SONNET_MODEL','ANTHROPIC_DEFAULT_OPUS_MODEL',
            'ANTHROPIC_DEFAULT_HAIKU_MODEL','ANTHROPIC_DEFAULT_FABLE_MODEL','CLAUDE_CODE_SUBAGENT_MODEL']:
 assert env[key]==broker_model
# T3's explicit model selection must reach the binary unchanged.
import runpy
args=['claude','--model','claude-opus-4-7','--print','hello']
for native,binary in [(True,'/home/ubuntu/.local/bin/claude'),(False,'/usr/local/libexec/claude')]:
 with patch('sys.argv',args),patch.dict(os.environ,{'HOME':'/home/ubuntu'}),patch('os.access',side_effect=lambda p,m:native or str(p)=='/usr/local/libexec/claude'),patch('pathlib.Path.read_text',return_value='workspace-capability'),patch('os.execve') as execute:
  runpy.run_path('deploy/workspace-clis/claude-launch.py',run_name='__main__')
  assert execute.call_args.args[0]==binary
  assert execute.call_args.args[1]==args

assert pathlib.Path('templates/ubuntu-26.04/fleet-instructions.py').read_text().find("'claude': 'mcpServers'")>=0
`;
  // The caller may itself be a coding agent with these settings in its environment.
  execFileSync("python3", ["-c", script], { env: { PATH: process.env.PATH } });
});
