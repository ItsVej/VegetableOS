import { execFileSync } from "node:child_process";
import test from "node:test";
test("Claude artifact verification rejects tampering and launcher uses only workspace capability", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile, hashlib, os
from unittest.mock import patch
def module(name):
 spec=importlib.util.spec_from_file_location(name,'deploy/workspace-clis/'+('install.py' if name=='install' else 'claude-launch.py'))
 m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
m=module('install'); launch=module('launch')
pin=m.PINS['claude']
assert pin['version']=='2.1.311' and pin['size']==293776752
assert pin['sha256']=='86dc1fcc69498159eaf15f446613e847010f9036bfbbdffd4c49350be8489ada'
assert '/2.1.311/linux-x64/claude' in pin['url']
with tempfile.TemporaryDirectory() as directory:
 p=pathlib.Path(directory)/'artifact';p.write_bytes(b'fixture')
 size=7; sha=hashlib.sha256(b'fixture').hexdigest()
 m.verify(p,size,sha)
 p.write_bytes(b'tamper!')
 try:m.verify(p,size,sha)
 except ValueError:pass
 else:raise AssertionError('accepted corrupt artifact')
os.environ['ANTHROPIC_API_KEY']='provider-secret'
os.environ['CLAUDE_CODE_OAUTH_TOKEN']='provider-secret'
env=launch.environment('workspace-capability')
assert env['ANTHROPIC_AUTH_TOKEN']=='workspace-capability'
assert env['ANTHROPIC_BASE_URL']=='http://10.231.0.1:8444'
assert 'provider-secret' not in str(env)
for key in ['DISABLE_AUTOUPDATER','DISABLE_UPDATES','CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC',
            'CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL','CLAUDE_CODE_DISABLE_AUTO_MEMORY',
            'CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS','CLAUDE_CODE_SUBAGENT_MODEL_FORCE']:
 assert env[key]=='1'
assert env['CLAUDE_CODE_MAX_OUTPUT_TOKENS']=='8192' and env['MAX_THINKING_TOKENS']=='0'
assert env['NO_PROXY']==env['no_proxy']=='10.231.0.1,127.0.0.1,localhost'
import re
broker_model=re.search(r'pub const CLAUDE_MODEL: &str = "([^"]+)"',pathlib.Path('crates/veg-common/src/lib.rs').read_text()).group(1)
for key in ['ANTHROPIC_MODEL','ANTHROPIC_DEFAULT_SONNET_MODEL','ANTHROPIC_DEFAULT_OPUS_MODEL',
            'ANTHROPIC_DEFAULT_HAIKU_MODEL','ANTHROPIC_DEFAULT_FABLE_MODEL','CLAUDE_CODE_SUBAGENT_MODEL']:
 assert env[key]==broker_model
# T3's explicit model selection must reach the binary unchanged.
import runpy
args=['claude','--model','claude-opus-4-7','--print','hello']
with patch('sys.argv',args),patch('pathlib.Path.read_text',return_value='workspace-capability'),patch('os.execve') as execute:
 runpy.run_path('deploy/workspace-clis/claude-launch.py',run_name='__main__')
 assert execute.call_args.args[0]=='/usr/local/libexec/claude'
 assert execute.call_args.args[1]==args

assert pathlib.Path('templates/ubuntu-26.04/fleet-instructions.py').read_text().find("'claude': 'mcpServers'")>=0
`,
  ]);
});
