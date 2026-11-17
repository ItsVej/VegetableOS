#!/usr/bin/python3
"""Capability-only Muse profile checks; Meta's launcher owns installs and updates."""
import importlib.util
import json
import os
from pathlib import Path
import tempfile
from unittest.mock import patch

HERE=Path(__file__).resolve().parent

def load(name):
    spec=importlib.util.spec_from_file_location(name,HERE/(name+'.py'))
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

launch=load('muse-launch')
with patch.dict(os.environ,{'META_API_KEY':'vendor-secret','MUSE_HOME':'vendor-secret','OPENAI_API_KEY':'vendor-secret','XDG_CONFIG_HOME':'owner-config'},clear=True):
    env=launch.environment(Path('/private/profile'))
    assert 'vendor-secret' not in str(env) and 'owner-config' not in str(env)
    assert env['XDG_CONFIG_HOME']=='/private/profile/config'
    assert env['XDG_DATA_HOME']=='/private/profile/data'
    assert 'MUSE_NO_AUTO_UPDATE' not in env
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
print('MUSE-PROFILE PASS')
