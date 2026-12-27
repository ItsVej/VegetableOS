import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("../templates/ubuntu-26.04/t3-provider-settings.py", import.meta.url));
test("T3 settings merge preserves owner data and refuses unsafe files", () => {
  const result = spawnSync(
    "python3",
    [
      "-I",
      "-c",
      `
import json, os, pathlib, runpy, stat, sys, tempfile
module = runpy.run_path(sys.argv[1])
merge = module['merge']
with tempfile.TemporaryDirectory() as root:
    home = pathlib.Path(root)
    executable = home / 'opencode'
    executable.write_text('#!/bin/sh\\nexit 0\\n')
    executable.chmod(0o755)
    providers = (('opencode', str(executable)),)
    settings = home / '.t3/userdata/settings.json'
    merge(home, (('opencode', str(home / 'missing')),))
    assert not settings.exists(), 'absent CLI must not be registered'
    merge(home, providers)
    assert json.loads(settings.read_bytes()) == {'enableProviderUpdateChecks': False, 'providerInstances': {'opencode': {'driver': 'opencode', 'enabled': True, 'config': {'binaryPath': '/usr/local/bin/opencode'}}}}
    assert stat.S_IMODE(settings.stat().st_mode) == 0o600
    assert settings.stat().st_uid == os.getuid()
    before = settings.stat()
    merge(home, providers)
    assert settings.stat() == before, 'idempotency must avoid rewriting'
    owner = {'favorites': ['a'], 'idleCompaction': True, 'enableProviderUpdateChecks': True, 'providerInstances': {
        'custom': {'driver': 'grok', 'enabled': False},
        'opencode': {'driver': 'opencode', 'displayName': 'My agent', 'config': {'custom': 1}}}}
    settings.write_text(json.dumps(owner))
    settings.chmod(0o640)
    merge(home, providers)
    owner['providerInstances']['opencode']['enabled'] = True
    owner['providerInstances']['opencode']['config']['binaryPath'] = '/usr/local/bin/opencode'
    assert json.loads(settings.read_bytes()) == owner
    assert stat.S_IMODE(settings.stat().st_mode) == 0o640
    owner['providerInstances']['opencode']['enabled'] = False
    settings.write_text(json.dumps(owner))
    before = settings.read_bytes()
    merge(home, providers)
    assert settings.read_bytes() == before, 'owner opt-out must win'
    owner['providerInstances']['opencode'] = {'driver': 'pi', 'displayName': 'Reused id'}
    settings.write_text(json.dumps(owner))
    before = settings.read_bytes()
    merge(home, providers)
    assert settings.read_bytes() == before, 'owner entry for another driver must win'
    settings.chmod(0o4640)
    owner['providerInstances']['opencode'] = {'driver': 'opencode'}
    settings.write_text(json.dumps(owner))
    merge(home, providers)
    assert stat.S_IMODE(settings.stat().st_mode) == 0o640, 'special mode bits must not be copied'
    assert ('codex', '/usr/local/bin/codex') in module['PROVIDERS']
    for driver, binary in [('codex','/usr/local/bin/codex'),('opencode','/usr/local/bin/opencode'),('antigravity','/usr/local/bin/agy'),('muse','/usr/local/bin/muse')]:
        manual = ((driver, str(executable)),)
        settings.write_text('{}')
        merge(home, manual)
        assert json.loads(settings.read_text())['enableProviderUpdateChecks'] is False
        entry = json.loads(settings.read_text())['providerInstances'][driver]
        assert entry == {'driver':driver,'enabled':True,'config':{'binaryPath':binary}}
        entry['config']['binaryPath'] = '/owner/agent'
        settings.write_text(json.dumps({'enableProviderUpdateChecks':True,'providerInstances':{driver:entry}}))
        before = settings.read_bytes()
        merge(home, manual)
        assert settings.read_bytes() == before, 'owner binary override and update-check choice must win'
        entry['enabled'] = False
        settings.write_text(json.dumps({'enableProviderUpdateChecks':False,'providerInstances':{driver:entry}}))
        before = settings.read_bytes()
        merge(home, manual)
        assert settings.read_bytes() == before, 'manual provider opt-out must win'
    # T3 0.1.10+ refuses Google's old ACP server: move the earlier managed path only.
    manual = (('antigravity', str(executable)),)
    old = {'enableProviderUpdateChecks':False,'providerInstances':{'antigravity':{'driver':'antigravity','enabled':True,'config':{'binaryPath':'/usr/local/bin/agy_acp_server.par','other':1}}}}
    settings.write_text(json.dumps(old))
    merge(home, manual)
    assert json.loads(settings.read_text())['providerInstances']['antigravity']['config'] == {'binaryPath':'/usr/local/bin/agy','other':1}
    def refused():
        try:
            merge(home, providers)
        except (ValueError, OSError):
            return
        raise AssertionError('unsafe input accepted')
    for raw in [b'{invalid owner JSON', b'[]', b'{"providerInstances": null}',
                b'{"providerInstances":{"opencode":42}}', b' ' * (1024*1024+1)]:
        settings.write_bytes(raw)
        refused()
        assert settings.read_bytes() == raw
    settings.unlink()
    victim = home / 'owner-data'
    victim.write_text('{}')
    settings.symlink_to(victim)
    refused()
    assert settings.is_symlink() and victim.read_text() == '{}'
    settings.unlink()
    settings.mkdir()
    refused()
    settings.rmdir()
    userdata = settings.parent
    userdata.rmdir()
    userdata.symlink_to(home, target_is_directory=True)
    refused()
    assert not (home / 'settings.json').exists()
    assert not list(home.rglob('.settings-*')), 'temporary files must be cleaned up'
`,
      script,
    ],
    { encoding: "utf8" },
  );
  assert.equal(result.status, 0, result.stderr);
});
