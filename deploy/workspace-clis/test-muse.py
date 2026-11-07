#!/usr/bin/python3
"""Capability-only Muse profile and actual raw-artifact guest install checks."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
from unittest.mock import patch

HERE=Path(__file__).resolve().parent

def load(name):
    spec=importlib.util.spec_from_file_location(name,HERE/(name+'.py'))
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

install=load('install');launch=load('muse-launch')
assert install.PINS['muse']['version']=='1.4.14-R7309.1'
with patch.dict(os.environ,{'META_API_KEY':'vendor-secret','MUSE_HOME':'vendor-secret','OPENAI_API_KEY':'vendor-secret','XDG_CONFIG_HOME':'owner-config'},clear=True):
    env=launch.environment(Path('/private/profile'))
    assert 'vendor-secret' not in str(env) and 'owner-config' not in str(env)
    assert env['XDG_CONFIG_HOME']=='/private/profile/config'
    assert env['XDG_DATA_HOME']=='/private/profile/data'
    assert env['MUSE_NO_AUTO_UPDATE']=='1'
for args in [['login'],['auth'],['--base-url=https://meta.ai'],['serve','--provider','local'],['serve','--model','gpt-other'],['serve','-c','endpoint_transport={}']]:
    try:launch.arguments(args)
    except ValueError:pass
    else:raise AssertionError('vendor credential or endpoint override accepted')
for args in [['serve','--trust-workspace'],['serve','--trust-workspace','--disable-sandbox'],['serve','--disable-shell','--disable-write','--no-session-log']]:
    assert launch.arguments(args)==[*args,'--provider','meta','--contributor-mode','off']
assert '--model' in launch.arguments(['serve','--model','muse-future-2.0'])
with tempfile.TemporaryDirectory() as temporary:
    root=Path(temporary);profile=root/'profile'
    launch.configure(profile,'fixture-capability')
    directory=profile/'config/muse'
    assert json.loads((directory/'settings.json').read_text())=={'schema_version':1,'endpoint_transport':{'base_url':'http://10.231.0.1:8444/v1','auth':'bearer'}}
    assert json.loads((directory/'auth.json').read_text())=={'schema_version':1,'providers':{'meta':{'api_key':'fixture-capability'}}}
    assert (directory/'auth.json').stat().st_mode&0o777==0o600
    (profile/'data/history-fixture').write_text('preserve')
    launch.configure(profile,'refreshed-capability')
    assert (profile/'data/history-fixture').read_text()=='preserve'
    assert 'refreshed-capability' in (directory/'auth.json').read_text()
    victim=root/'owner-auth';victim.write_text('preserve owner')
    (directory/'auth.json').unlink();(directory/'auth.json').symlink_to(victim)
    try:launch.configure(profile,'fixture-capability')
    except ValueError:pass
    else:raise AssertionError('symlink credential file accepted')
    assert victim.read_text()=='preserve owner'
    raw=b'fixture raw Muse artifact, never executed\n'
    pin=dict(install.PINS['muse'],size=len(raw),sha256=hashlib.sha256(raw).hexdigest())
    script=install.GUEST_INSTALL.replace('/usr/local',str(root/'usr/local')).replace('/usr/share/doc',str(root/'usr/share/doc'))
    def guest():
        with patch.object(sys,'stdin',SimpleNamespace(buffer=io.BytesIO(raw))):
            exec(script,{'PIN':pin,'NAME':'muse','LAUNCHER':'#!/usr/bin/python3\n# fixture\n'})
    guest();binary=root/'usr/local/libexec/muse';assert binary.read_bytes()==raw
    assert 'Meta Muse Code' in (root/'usr/share/doc/vegetableos/muse/NOTICE').read_text()
    pin['sha256']='0'*64
    try:guest()
    except ValueError:pass
    else:raise AssertionError('corrupt raw artifact accepted')
    assert binary.read_bytes()==raw
print('MUSE-INSTALL-PROFILE PASS')
