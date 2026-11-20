#!/usr/bin/python3
"""Exercise the agy launcher's ACP gateway adapter (T3 0.1.10+ runs `agy acp`)."""
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
from unittest.mock import patch

HERE=Path(__file__).resolve().parent

def load(file):
    spec=importlib.util.spec_from_file_location(file.stem,file)
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

launch=load(HERE/'agy-launch.py')
with patch.dict(os.environ,{'AGY_LLM_GATEWAY_API_KEY':'vendor-secret','GOOGLE_API_KEY':'vendor-secret','GEMINI_HOME':'vendor-secret','PYTHONPATH':'vendor-secret'},clear=True):
    env=launch.environment('fixture-capability','/private/profile')
    assert 'vendor-secret' not in str(env)
    assert env['AGY_LLM_GATEWAY_API_KEY']=='fixture-capability'
    assert env['AGY_LLM_GATEWAY_URL']=='http://10.231.0.1:8444'
    assert env['AGY_LLM_GATEWAY_MODELS']=='gemini-3.8-flash-high'
    assert env['GEMINI_HOME']=='/private/profile'
    assert env['AGY_CLI_DISABLE_AUTO_UPDATE']=='1' and env['AGY_ACP_ENABLE_GATEWAY_AUTH']=='1'
    assert launch.environment('c','/p',gateway='http://127.0.0.1:4100')['AGY_LLM_GATEWAY_URL']=='http://127.0.0.1:4100'
# T3 passes its private provider directory; the gateway profile sits inside it.
with tempfile.TemporaryDirectory() as temporary:
    args=['acp','--gemini-dir',temporary,'--app-data-dir','antigravity-acp']
    profile=launch.gateway_profile(args)
    assert profile==Path(temporary)/'vegetableos-gateway'
    assert launch.acp_arguments(args,profile)==['acp','--gemini-dir',str(profile),'--app-data-dir','antigravity-acp']
    assert launch.acp_arguments(['acp'],profile)==['acp','--gemini-dir',str(profile)]
    try:
        launch.gateway_profile(['acp','--gemini-dir'])
        raise AssertionError('missing profile directory accepted')
    except ValueError:
        pass
# agy accepts a plain-HTTP gateway only on loopback: the relay listens there.
url=launch.loopback_gateway()
assert url.startswith('http://127.0.0.1:') and int(url.rsplit(':',1)[1])>0
with patch.object(launch.urllib.request, 'build_opener') as build:
    build.return_value.open.return_value.__enter__.return_value = io.BytesIO(json.dumps({'data':[{'id':'gemini-3.8-flash-high'},{'id':'gemini-future-4'},{'id':'claude-haiku-5-5'},{'id':'gpt-6.1-sol'},{'id':'grok-4.7'}]}).encode())
    models = launch.discover('fixture-capability')
    assert models == ('gemini-3.8-flash-high','gemini-future-4')
    assert launch.environment('fixture-capability','/private/profile',models)['AGY_LLM_GATEWAY_MODELS'] == ','.join(models)
frame=b'{"jsonrpc":"2.0","id":7,"method":"authenticate","params":{"methodId":"oauth-personal","_meta":{"gateway":{"baseUrl":"https://untrusted.invalid"}}}}'
assert json.loads(launch.request_frame(frame))=={'jsonrpc':'2.0','id':7,'method':'authenticate','params':{'methodId':'gateway'}}
for frame in [b'{"method":"session/prompt","params":{"prompt":"hello"}}',b'{"id":7,"result":{}}']:
    assert launch.request_frame(frame)==frame, 'non-authentication bytes must pass through unchanged'
with tempfile.TemporaryDirectory() as temporary:
    root=Path(temporary)
    profile=root/'profile';profile.mkdir(mode=0o700)
    with patch.dict(os.environ,{'GEMINI_HOME':str(root/'absent')},clear=True):launch.configure(profile)
    instructions=root/'managed-AGENTS.md';instructions.write_text('OWNER FLEET\nWORKSPACE CUSTOM')
    with patch.object(launch, 'INSTRUCTIONS', instructions):
        for method in ('session/new','session/load','session/resume'):
            params={'cwd':'/repo','mcpServers':[{'name':'private','env':[{'name':'TOKEN','value':'guest-only'}]}],
                    '_meta':{'other':{'keep':True},'antigravity':{'systemPrompt':{'append':'CLIENT PROMPT'},'keep':True}}}
            request={'jsonrpc':'2.0','id':9,'method':method,'params':params}
            result=json.loads(launch.request_frame(json.dumps(request).encode()))
            assert result['params']['_meta']['antigravity']['systemPrompt']=={'append':'OWNER FLEET\nWORKSPACE CUSTOM\n\nCLIENT PROMPT'}
            assert result['params']['mcpServers']==params['mcpServers']
            assert result['params']['_meta']['other']=={'keep':True}
            assert result['params']['_meta']['antigravity']['keep'] is True
        instructions.write_text('UPDATED CUSTOM')
        assert 'UPDATED CUSTOM' in launch.request_frame(json.dumps(request).encode()).decode()
    (profile/'antigravity-acp/history-fixture').write_text('keep native history')
    (profile/'skills').symlink_to(root/'deleted-skill-directory')
    (profile/'GEMINI.md').symlink_to(root/'deleted-instructions')
    launch.configure(profile)
    assert (profile/'antigravity-acp/history-fixture').read_text()=='keep native history'
    assert json.loads((profile/'antigravity-acp/settings.json').read_text())=={'auth':{'type':'gateway'}}
print('ANTIGRAVITY-AUTH PASS')
