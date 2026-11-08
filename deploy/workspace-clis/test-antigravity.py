#!/usr/bin/python3
"""Exercise actual bounded guest installer and the local ACP auth adapter."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
from types import SimpleNamespace
from unittest.mock import patch
import zipfile

HERE=Path(__file__).resolve().parent

def load(file):
    spec=importlib.util.spec_from_file_location(file.stem,file)
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

install=load(HERE/'install.py');launch=load(HERE/'antigravity-launch.py')
with patch.dict(os.environ,{'AGY_LLM_GATEWAY_API_KEY':'vendor-secret','GOOGLE_API_KEY':'vendor-secret','GEMINI_HOME':'vendor-secret','PYTHONPATH':'vendor-secret'},clear=True):
    env=launch.environment('fixture-capability','/private/profile')
    assert 'vendor-secret' not in str(env)
    assert env['AGY_LLM_GATEWAY_API_KEY']=='fixture-capability'
    assert env['AGY_LLM_GATEWAY_URL']=='http://10.231.0.1:8444'
    assert env['AGY_LLM_GATEWAY_MODELS']=='gemini-3.8-flash-high'
    assert env['GEMINI_HOME']=='/private/profile'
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
    raw=b'fixture ACP bytes, never executed';harness=b'fixture harness bytes, never executed'
    def archive(extra=False,symlink=False):
        output=io.BytesIO()
        with zipfile.ZipFile(output,'w',compression=zipfile.ZIP_DEFLATED) as bundle:
            for name,data in [('agy_acp_server.par',raw),('localharness_external',harness)]:
                info=zipfile.ZipInfo(name);info.external_attr=((stat.S_IFLNK if symlink else stat.S_IFREG)|0o755)<<16
                bundle.writestr(info,data)
            if extra:bundle.writestr('unexpected',b'no')
        return output.getvalue()
    data=archive()
    pin=dict(install.PINS['antigravity'],size=len(data),sha256=hashlib.sha256(data).hexdigest(),binary_size=len(raw),binary_sha256=hashlib.sha256(raw).hexdigest(),harness_size=len(harness),harness_sha256=hashlib.sha256(harness).hexdigest())
    script=install.GUEST_INSTALL_ANTIGRAVITY.replace('/usr/local',str(root/'usr/local')).replace('/usr/share/doc',str(root/'usr/share/doc'))
    launcher='#!/usr/bin/python3\n# fixture\n'
    notices=b'fixture native notices\n'
    notice_exit=0
    def native_notices(command,**kwargs):
        assert command[-2:]==['--uid=','--notices']
        assert kwargs['cwd']==kwargs['env']['HOME']==kwargs['env']['TMPDIR']
        assert kwargs['user']==kwargs['group']==1000 and kwargs['extra_groups']==[]
        assert kwargs['timeout']==60
        kwargs['stdout'].write(notices);kwargs['stdout'].flush()
        return SimpleNamespace(returncode=notice_exit)
    def guest():
        with patch.object(sys,'stdin',SimpleNamespace(buffer=io.BytesIO(data))),patch.object(subprocess,'run',side_effect=native_notices),patch.object(os,'chown') as chown:
            exec(script,{'PIN':pin,'NAME':'antigravity','LAUNCHER':launcher})
            chown.assert_called_once()
            assert chown.call_args.args[1:]==(1000,1000)
    guest();destination=root/'usr/local/libexec/antigravity-1.4.1'
    assert (destination/'server.par').read_bytes()==raw
    assert (destination/'localharness_external').read_bytes()==harness
    assert (root/'usr/local/bin/agy_acp_server.par').resolve()==destination/'launch.py'
    assert (destination/'launch.py').read_text()==launcher
    assert 'fixture native notices' in (root/'usr/share/doc/vegetableos/antigravity/NOTICE').read_text()
    orphan=destination/'.server.par-99999999';orphan.write_bytes(b'stale partial')
    guest();assert not orphan.exists()
    for notices,notice_exit in [(b'',0),(b'error',1)]:
        try:guest()
        except ValueError:pass
        else:raise AssertionError('empty or failed notices accepted')
    notices=b'fixture native notices\n';notice_exit=0
    # Both artifacts must verify before either replaces a known installation.
    pin['harness_sha256']='0'*64
    try:guest()
    except ValueError:pass
    else:raise AssertionError('invalid sibling digest accepted')
    assert (destination/'server.par').read_bytes()==raw and (destination/'localharness_external').read_bytes()==harness
    assert not list(destination.glob('.*-*'))
    for data in (archive(extra=True),archive(symlink=True)):
        pin.update(size=len(data),sha256=hashlib.sha256(data).hexdigest())
        try:guest()
        except ValueError:pass
        else:raise AssertionError('unsafe ZIP members accepted')
print('ANTIGRAVITY-INSTALL-AUTH PASS')
