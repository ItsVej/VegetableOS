import { test } from "node:test";
import assert from "node:assert/strict";
import {
  mkdtempSync,
  mkdirSync,
  writeFileSync,
  readFileSync,
  rmSync,
  symlinkSync,
  existsSync,
  statSync,
  linkSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

test("start-time MCP merge preserves settings, is idempotent, leaves parse failures untouched and checks veg-guest", () => {
  const root = mkdtempSync(join(tmpdir(), "veg-mcp-"));
  try {
    const source = readFileSync("templates/ubuntu-26.04/fleet-instructions.py", "utf8");
    const script = source
      .replaceAll("'/etc/", `'${root}/etc/`)
      .replaceAll("'/usr/", `'${root}/usr/`)
      .replaceAll("'/home/", `'${root}/home/`)
      .replace('HOME = "/home/ubuntu"', `HOME = "${root}/home/ubuntu"`)
      .replace(
        'user = pwd.getpwnam("ubuntu")',
        'user = __import__("types").SimpleNamespace(pw_uid=1234, pw_gid=5678)',
      )
      .replaceAll("os.fchown(child, *home_owner())", "os.fchown(child, os.getuid(), os.getgid())")
      .replace(
        "os.fchown(stream.fileno(), *home_owner())",
        "assert home_owner() == (1234, 5678); os.fchown(stream.fileno(), os.getuid(), os.getgid())",
      );
    const run = () => {
      const result = spawnSync("python3", ["-c", script, "--mcp"], { encoding: "utf8" });
      assert.equal(result.status, 0, result.stderr);
      return JSON.parse(result.stdout);
    };
    assert.equal(run().state, "template-refresh-required");
    assert.equal(existsSync(join(root, "home/ubuntu")), false);
    mkdirSync(join(root, "usr/local/bin"), { recursive: true });
    writeFileSync(join(root, "usr/local/bin/veg-guest"), "#!/bin/sh\n", { mode: 0o755 });
    const home = join(root, "home/ubuntu");
    assert.equal(run().state, "ready");
    assert.equal(existsSync(home), false, "no client means no config folders");
    for (const client of ["codex", "opencode", "claude"])
      writeFileSync(join(root, "usr/local/bin", client), "");
    mkdirSync(join(home, ".codex"), { recursive: true });
    mkdirSync(join(home, ".config/opencode"), { recursive: true });
    const toml =
      'model = "user-model"\n[other]\nvalue = 17\n[mcp_servers.other]\ncommand = "other"\n[mcp_servers.veg-mcp]\ncommand = "old"\nurl = "https://old.example"\nbearer_token_env_var = "OLD"\nenv_vars = ["VEG_TASK_TOKEN", "CUSTOM"]\ncustom = true\n';
    writeFileSync(join(home, ".codex/config.toml"), toml);
    const original = {
      theme: "custom",
      mcp: {
        other: { command: ["other"] },
        "veg-mcp": {
          stale: true,
          enabled: false,
          environment: { KEEP: "yes" },
          url: "https://old",
          oauth: {},
        },
      },
    };
    writeFileSync(join(home, ".config/opencode/opencode.json"), JSON.stringify(original));
    writeFileSync(
      join(home, ".claude.json"),
      '{"preferences":{"mode":"user"},"mcpServers":{"other":{"command":"other"},"veg-mcp":{"env":{"KEEP":"yes"},"type":"http","url":"https://old.example","headers":{"X":"1"}}}}',
    );
    assert.equal(run().state, "ready");
    const files = [".codex/config.toml", ".config/opencode/opencode.json", ".claude.json", ".mcp.json"];
    const once = files.map((f) => readFileSync(join(home, f), "utf8"));
    assert.equal(run().state, "ready");
    assert.deepEqual(
      files.map((f) => readFileSync(join(home, f), "utf8")),
      once,
    );
    assert.match(once[0], /^\["mcp_servers"\."veg-mcp"\]$/m);
    const parsed = spawnSync(
      "python3",
      ["-c", "import tomllib,json,sys;print(json.dumps(tomllib.loads(sys.stdin.read())))"],
      { input: once[0], encoding: "utf8" },
    );
    const codex = JSON.parse(parsed.stdout);
    assert.equal(codex.model, "user-model");
    assert.equal(codex.other.value, 17);
    assert.equal(codex.mcp_servers.other.command, "other");
    assert.deepEqual(codex.mcp_servers["veg-mcp"], {
      command: join(root, "usr/local/bin/veg-guest"),
      args: ["mcp"],
      tool_timeout_sec: 930,
      default_tools_approval_mode: "approve",
      env_vars: ["VEG_TASK_TOKEN", "CUSTOM"],
      custom: true,
      enabled: true,
    });
    const opencode = JSON.parse(once[1]);
    assert.equal(opencode.theme, "custom");
    assert.deepEqual(opencode.mcp.servers.other, original.mcp.other);
    assert.deepEqual(opencode.mcp.servers["veg-mcp"], {
      stale: true,
      type: "local",
      command: [join(root, "usr/local/bin/veg-guest"), "mcp"],
      disabled: false,
      codemode: false,
      timeout: { startup: 930000, catalog: 930000, execution: 930000 },
      environment: { KEEP: "yes" },
    });
    assert.deepEqual(JSON.parse(once[2]).preferences, { mode: "user" });
    assert.deepEqual(JSON.parse(once[2]).mcpServers["veg-mcp"].env, { KEEP: "yes" });
    assert.equal(JSON.parse(once[2]).mcpServers["veg-mcp"].type, "stdio");
    assert.equal(
      JSON.parse(once[2]).mcpServers["veg-mcp"].url,
      undefined,
      "remote transport keys are removed",
    );
    assert.equal(JSON.parse(once[2]).mcpServers["veg-mcp"].headers, undefined);
    for (const file of files) {
      const info = statSync(join(home, file));
      assert.equal(info.mode & 0o777, 0o600);
      assert.equal(info.uid, process.getuid());
      assert.equal(info.gid, process.getgid());
    }
    // Missing client directories are created for ubuntu, never root.
    rmSync(join(home, ".config/opencode"), { recursive: true });
    assert.equal(run().state, "ready");
    const directoryInfo = statSync(join(home, ".config/opencode"));
    assert.equal(directoryInfo.uid, process.getuid());
    assert.equal(directoryInfo.gid, process.getgid());
    // Existing timeout overrides survive too.
    writeFileSync(join(home, files[0]), once[0].replace("930", "999"));
    assert.equal(run().state, "ready");
    assert.match(readFileSync(join(home, files[0]), "utf8"), /999/);
    for (const file of files) writeFileSync(join(home, file), "broken [");
    assert.equal(run().state, "error");
    for (const file of files) assert.equal(readFileSync(join(home, file), "utf8"), "broken [");
    rmSync(join(home, ".codex/config.toml"));
    const outside = join(root, "outside");
    writeFileSync(outside, "do not touch");
    linkSync(outside, join(home, ".codex/config.toml"));
    assert.equal(run().state, "error");
    assert.equal(readFileSync(join(home, ".codex/config.toml"), "utf8"), "do not touch");
    assert.equal(statSync(join(home, ".codex/config.toml")).nlink, 2);
    assert.equal(readFileSync(outside, "utf8"), "do not touch");
    rmSync(join(home, ".codex/config.toml"));
    symlinkSync(outside, join(home, ".codex/config.toml"));
    assert.equal(run().state, "error");
    assert.equal(readFileSync(outside, "utf8"), "do not touch");
    rmSync(join(root, "usr/local/bin/veg-guest"));
    symlinkSync(outside, join(root, "usr/local/bin/veg-guest"));
    assert.equal(run().state, "template-refresh-required");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("owner MCP entries generate per-harness configs, remove only managed names and restore veg-mcp", () => {
  const source = readFileSync("templates/ubuntu-26.04/fleet-instructions.py", "utf8");
  const code = `${source.split("if __name__ == '__main__':")[0]}
import tomllib
managed = {'clock': {'type':'catalog','package':'clock'}, 'web': {'type':'remote','url':'https://example.com/mcp','env_names':['API_KEY']}, 'local': {'type':'stdio','command':'/usr/bin/python3','args':[],'env_names':['TOKEN']}}
for kind, key in [('codex','mcp_servers'), ('opencode','mcp'), ('claude','mcpServers')]:
    old = '[mcp_servers.custom]\\ncommand="keep"\\n[mcp_servers.veg-mcp]\\nenabled=false\\n' if kind == 'codex' else json.dumps({key:{'custom':{'command':'keep'},'veg-mcp':{'enabled':False}}})
    merged = merge_mcp(old, kind, managed)
    parsed = tomllib.loads(merged) if kind == 'codex' else json.loads(merged)
    servers = parsed[key]["servers"] if kind == "opencode" else parsed[key]
    assert servers['custom']['command'] == 'keep'
    assert servers['veg-mcp'].get('enabled', True)
    assert not servers['veg-mcp'].get('disabled', False)
    assert servers['veg-owner-web']['url'] == 'https://example.com/mcp'
    assert 'API_KEY' in str(servers['veg-owner-web'])
    sse = merge_mcp(merged, kind, {'events': {'type':'remote','url':'https://example.com/sse','sse':True}})
    sse_servers = (tomllib.loads(sse) if kind == 'codex' else json.loads(sse))[key]
    if kind == 'opencode':
        sse_servers = sse_servers['servers']
    assert ('veg-owner-events' in sse_servers) == (kind != 'codex')
    if kind == 'claude':
        assert sse_servers['veg-owner-events']['type'] == 'sse'
    assert 'clock.py' in str(servers['veg-owner-clock'])
    assert 'TOKEN' in str(servers['veg-owner-local'])
    removed = merge_mcp(merged, kind, {})
    parsed = tomllib.loads(removed) if kind == 'codex' else json.loads(removed)
    servers = parsed[key]['servers'] if kind == 'opencode' else parsed[key]
    assert set(servers) == {'custom','veg-mcp'}
    assert merge_mcp(merged, kind, managed) == merged
mixed = json.dumps({'mcp': {'timeout': {'execution': 1234}, 'custom': {'type': 'local', 'command': ['keep']}, 'veg-owner-old': {'type': 'local', 'command': ['old']}}})
updated = merge_mcp(mixed, 'opencode', {})
parsed = json.loads(updated)['mcp']
assert parsed['timeout'] == {'execution': 1234}
assert set(parsed) == {'timeout', 'servers'}
assert set(parsed['servers']) == {'custom', 'veg-mcp'}
assert parsed['servers']['custom']['command'] == ['keep']
assert merge_mcp(updated, 'opencode', {}) == updated
issues = []
merged = json.loads(merge_mcp('{}','claude',{'x':{'type':'stdio','command':'/not-installed','args':[]},'web':{'type':'remote','url':'https://example.com/mcp'}},issues))
assert 'veg-owner-x' not in merged['mcpServers']
assert 'veg-owner-web' in merged['mcpServers']
assert 'veg-mcp' in merged['mcpServers']
assert issues
`;
  const run = spawnSync("python3", ["-c", code], { encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
});
