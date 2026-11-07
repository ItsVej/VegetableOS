#!/usr/bin/python3
"""Bounded runtime-install and broker-profile regression checks; no vendor calls."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from types import SimpleNamespace
from unittest.mock import patch


def load(file):
    spec=importlib.util.spec_from_file_location(file.stem,file)
    result=importlib.util.module_from_spec(spec);spec.loader.exec_module(result)
    return result


HERE=Path(__file__).resolve().parent
install=load(HERE/'install.py')
launch=load(HERE/'grok-launch.py')
assert install.PINS['grok']['version']=='1.0.77'
# The decoder path intentionally follows the reviewed template runtime pin.
downloads=json.loads((HERE.parents[1]/'templates/ubuntu-26.04/downloads.json').read_text())
assert any(a['name']=='node-v24.19.0-linux-x64.tar.gz' for a in downloads['artifacts'])
assert install.PINS['grok']['sha256']=='09025f571741742aac83edaeebab934288b0ad816acae05003a85f849b888e51'
assert install.PINS['grok']['binary_sha256']=='b702950aa5827d855e493278ab6215a4e0f5bceb5bba6c6243a9f55cdd143b0a'
with patch.dict(os.environ,{'XAI_API_KEY':'vendor-secret','GROK_CONFIG':'vendor-secret','GOOGLE_API_KEY':'vendor-secret'},clear=True):
    environment=launch.environment('fixture-capability','/private/profile')
    assert 'vendor-secret' not in str(environment)
    assert environment['XAI_API_KEY']==environment['VEG_TASK_TOKEN']=='fixture-capability'
    assert environment['GROK_HOME']=='/private/profile'
for args in [['login'],['auth'],['agent','--reauth','stdio'],['--xai-api-base-url=https://x.ai'],['-m','grok-unapproved']]:
    try:launch.arguments(args,('grok-4.7',))
    except ValueError:pass
    else:raise AssertionError('unsafe Grok arguments accepted')
for args in [['--permission-mode','default','agent','stdio'],['--permission-mode','auto','agent','stdio'],['agent','--always-approve','stdio'],['-p','login','-m','grok-4.7']]:
    assert launch.arguments(args,('grok-4.7',))==args
with patch.object(Path,'read_text',return_value='unsafe\ncapability'):
    try:launch.capability()
    except ValueError:pass
    else:raise AssertionError('invalid capability accepted')
with tempfile.TemporaryDirectory() as temporary:
    root=Path(temporary)
    profile=root/'profile'
    launch.configure(profile,('grok-4.7',))
    config=tomllib.loads((profile/'requirements.toml').read_text())
    assert config['models']['default']=='grok-4.7'
    assert config['models']['allowed_models']==['grok-4.7']
    assert config['model']['grok-4.7']['model']=='grok-4.7'
    assert config['model']['grok-4.7']['base_url']=='http://10.231.0.1:8444/v1'
    assert config['model']['grok-4.7']['env_key']=='VEG_TASK_TOKEN'
    assert config['model']['grok-4.7']['api_backend']=='responses'
    assert not config['features']['telemetry'] and not config['telemetry']['trace_upload']
    assert not config['features']['codebase_indexing'] and not config['cli']['auto_update']
    assert (profile/'config.toml').stat().st_mode&0o777==0o600
    (profile/'config.toml').unlink();victim=root/'owner-config';victim.write_text('preserved')
    (profile/'config.toml').symlink_to(victim)
    try:launch.configure(profile,('grok-4.7',))
    except ValueError:pass
    else:raise AssertionError('symlink config accepted')
    assert victim.read_text()=='preserved'
    # Execute the actual guest installer against a temporary /usr, with a tiny
    # fixture archive. Decode with managed Node; no vendor executable is run.
    raw=b'fixture executable bytes, never executed\n'
    br=subprocess.check_output(['node','-e',"const fs=require('node:fs'),z=require('node:zlib');fs.writeFileSync(1,z.brotliCompressSync(fs.readFileSync(0)));"],input=raw)
    payload=io.BytesIO()
    with tarfile.open(fileobj=payload,mode='w:gz') as archive:
        for name,value in [('package/bin/grok.br',br),('package/THIRD_PARTY_NOTICES.md',b'fixture notices\n')]:
            member=tarfile.TarInfo(name);member.size=len(value);archive.addfile(member,io.BytesIO(value))
    data=payload.getvalue()
    pin=dict(install.PINS['grok'],size=len(data),sha256=hashlib.sha256(data).hexdigest(),compressed_size=len(br),binary_size=len(raw),binary_sha256=hashlib.sha256(raw).hexdigest())
    script=install.GUEST_INSTALL.replace('/usr/local',str(root/'usr/local')).replace('/usr/share/doc',str(root/'usr/share/doc')).replace('/home/ubuntu/.volta/tools/image/node/24.19.0/bin/node',shutil.which('node'))
    execute=subprocess.run
    def decode(*args,**kwargs):
        assert kwargs.pop('user')==1000 and kwargs.pop('group')==1000 and kwargs.pop('extra_groups')==[]
        return execute(*args,**kwargs)
    def guest():
        with patch.object(sys,'stdin',SimpleNamespace(buffer=io.BytesIO(data))),patch.object(subprocess,'run',side_effect=decode):
            exec(script,{'PIN':pin,'NAME':'grok','LAUNCHER':'#!/usr/bin/python3\n# fixture\n'})
    guest()
    binary=root/'usr/local/libexec/grok'
    assert binary.read_bytes()==raw
    assert 'fixture notices' in (root/'usr/share/doc/vegetableos/grok/NOTICE').read_text()
    pin['binary_sha256']='0'*64
    try:guest()
    except ValueError:pass
    else:raise AssertionError('invalid executable digest accepted')
    assert binary.read_bytes()==raw, 'failed verification must preserve installed executable'
    assert not list((root/'usr/local/libexec').glob('.grok-*'))
print('RUNTIME-INSTALL-PROFILE PASS')
