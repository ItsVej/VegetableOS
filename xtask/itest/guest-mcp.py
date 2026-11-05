#!/usr/bin/env python3
"""Bench-only protocol checks using each agent's installed registration."""
import json
import os
import pathlib
import subprocess
import tomllib

assert 'VEG_TASK_TOKEN' not in os.environ
assert pathlib.Path('/run/veg-task-token').is_file()
home = pathlib.Path.home()
names = {'worktree', 'status', 'checkpoint', 'request_egress', 'request_publish', 'ask_owner', 'usage', 'metrics', 'list_workspace_peers', 'run_in_workspace'}
registrations = {
    'Codex': tomllib.loads((home / '.codex/config.toml').read_text())['mcp_servers']['veg-mcp'],
    'OpenCode': json.loads((home / '.config/opencode/opencode.json').read_text())['mcp']['servers']['veg-mcp'],
    'Claude Code config only': json.loads((home / '.claude.json').read_text())['mcpServers']['veg-mcp'],
    'generic': json.loads((home / '.mcp.json').read_text())['mcpServers']['veg-mcp'],
}
for label, config in registrations.items():
    command = config['command']
    if isinstance(command, str):
        command = [command, *config['args']]
    result = subprocess.run(command, input=json.dumps(dict(jsonrpc='2.0', id=1, method='tools/list'))+'\n', text=True, capture_output=True, check=True)
    tools = json.loads(result.stdout)['result']['tools']
    assert {t['name'] for t in tools} == names, (label, tools)
    print(label, 'registered veg-mcp lists all ten tools')

subprocess.run(['veg-guest', 'worktree', 'init', 'mcp-fixture'], check=True)
os.chdir('/workspace/mcp-fixture/main')
subprocess.run(['git', '-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', 'commit', '--allow-empty', '-m', 'fixture'], check=True)
p = subprocess.Popen(['veg-guest', 'mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def call(name, arguments):
    p.stdin.write(json.dumps(dict(jsonrpc='2.0',id=2,method='tools/call',params=dict(name=name,arguments=arguments)))+'\n')
    p.stdin.flush()
    return json.loads(p.stdout.readline())['result']
assert not call('worktree', {'name':'mcp-copy'})['isError']
assert pathlib.Path('/workspace/mcp-fixture/mcp-copy/.git').is_file()
model_usage = call('usage', {})
assert not model_usage['isError'], model_usage
model_usage = json.loads(model_usage['content'][0]['text'])
assert set(model_usage) == {'used'} and set(model_usage['used']) == {'dollars_micros', 'tokens', 'requests'}
assert all(isinstance(n, int) and n >= 0 for n in model_usage['used'].values())
assert call('usage', {'workspace':'beta'})['isError']
usage = call('metrics', {})
assert not usage['isError'], usage
usage = json.loads(usage['content'][0]['text'])
assert set(usage) == {'cpu_nanoseconds','memory_bytes','disk_bytes','network_received_bytes','network_sent_bytes'}
assert all(isinstance(n,int) and n >= 0 for n in usage.values())
assert call('metrics', {'workspace':'beta'})['isError']
checkpoint = call('checkpoint', {})
assert not checkpoint['isError'], checkpoint
assert set(json.loads(checkpoint['content'][0]['text'])) == {'snapshot', 'timestamp'}
assert call('checkpoint', {})['isError']
request = call('request_publish', dict(repo='owner/repo',branch='agent/task',expected_head='0'*40,new_head='a'*40))
assert not request['isError'], request
assert json.loads(request['content'][0]['text'])['state'] == 'pending'
p.stdin.close()
assert p.wait(timeout=5) == 0
assert (home/'CLAUDE.md').readlink() == pathlib.Path('AGENTS.md')
assert 'Pydantic' in (home/'AGENTS.md').read_text()
print('guest tenant isolation, local worktree and pending publish PASS')
