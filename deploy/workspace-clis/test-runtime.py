#!/usr/bin/python3
"""Bounded native-install and broker-profile regression checks; no vendor calls."""
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
from unittest.mock import patch


def load(file):
    spec=importlib.util.spec_from_file_location(file.stem,file)
    result=importlib.util.module_from_spec(spec);spec.loader.exec_module(result)
    return result


HERE=Path(__file__).resolve().parent
launch=load(HERE/'grok-launch.py')
with patch.dict(os.environ,{'XAI_API_KEY':'vendor-secret','GROK_CONFIG':'vendor-secret','GOOGLE_API_KEY':'vendor-secret'},clear=True):
    environment=launch.environment('fixture-capability','/private/profile')
    assert 'vendor-secret' not in str(environment)
    assert environment['XAI_API_KEY']==environment['VEG_TASK_TOKEN']=='fixture-capability'
    assert environment['GROK_HOME']=='/private/profile'
    assert 'GROK_DISABLE_AUTOUPDATER' not in environment
for args in [['login'],['auth'],['agent','--reauth','stdio'],['--xai-api-base-url=https://x.ai'],['-m','grok-unapproved']]:
    try:launch.arguments(args,('grok-4.7',))
    except ValueError:pass
    else:raise AssertionError('unsafe Grok arguments accepted')
for args in [['update'],['--permission-mode','default','agent','stdio'],['--permission-mode','auto','agent','stdio'],['agent','--always-approve','stdio'],['-p','login','-m','grok-4.7']]:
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
    assert not config['features']['codebase_indexing'] and 'auto_update' not in config['cli']
    assert (profile/'config.toml').stat().st_mode&0o777==0o600
    (profile/'config.toml').unlink();victim=root/'owner-config';victim.write_text('preserved')
    (profile/'config.toml').symlink_to(victim)
    try:launch.configure(profile,('grok-4.7',))
    except ValueError:pass
    else:raise AssertionError('symlink config accepted')
    assert victim.read_text()=='preserved'
    # The guest installer never re-runs a vendor installer for a present CLI.
    home=root/'home';(home/'.grok/bin').mkdir(parents=True)
    (home/'.grok/bin/grok').write_text('#!/bin/sh\n');(home/'.grok/bin/grok').chmod(0o755)
    subprocess.run([shutil.which('bash'),str(HERE/'install.sh'),'grok'],env={'HOME':str(home),'PATH':'/nonexistent'},check=True,stdin=subprocess.DEVNULL)
    # Antigravity can append its PATH after the managed line. A repeat start
    # must restore the broker path even when Codex is already installed.
    native=home/'.local/bin/codex'
    native.parent.mkdir(parents=True)
    native.write_text('#!/bin/sh\nexit 1\n')
    native.chmod(0o755)
    login=home/'.profile'
    original=login.read_text()+'export PATH="$HOME/.local/bin:$PATH"\n'
    login.write_text(original)
    fish=home/'.config/fish/config.fish'
    fish.parent.mkdir(parents=True)
    vendor='set -gx PATH "$HOME/.local/bin" $PATH\n'
    fish.write_text(vendor)
    env={'HOME':str(home),'PATH':'/usr/bin:/bin'}
    for attempt in range(2):
        subprocess.run(['/bin/bash',str(HERE/'install.sh'),'codex'],env=env,check=True)
        path=subprocess.check_output(['/bin/bash','-c','. "$HOME/.profile"; printf "%s" "$PATH"'],env=env,text=True)
        assert path.split(':')[0]=='/usr/local/bin'
        assert login.read_text().startswith(original)
        assert fish.read_text().startswith(vendor)
        assert fish.read_text().endswith('fish_add_path --path --prepend --move /usr/local/bin # VegetableOS broker launchers\n')
        if shutil.which('fish'):
            path=subprocess.check_output([shutil.which('fish'),'-c','echo $PATH[1]'],env=env,text=True)
            assert path.strip()=='/usr/local/bin'
        if attempt==0: repaired=login.read_bytes(),fish.read_bytes()
        else: assert (login.read_bytes(),fish.read_bytes())==repaired
    assert subprocess.run([shutil.which('bash'),str(HERE/'install.sh'),'unknown'],env={'HOME':str(home),'PATH':'/usr/bin:/bin'}).returncode==2
    with patch.object(launch.os,'access',return_value=True),patch.dict(os.environ,{'HOME':str(home)}):
        assert launch.binary()==str(home/'.grok/bin/grok')
    with patch.object(launch.os,'access',side_effect=lambda p,m:str(p)==launch.LEGACY):
        assert launch.binary()==launch.LEGACY
print('NATIVE-INSTALL-PROFILE PASS')
