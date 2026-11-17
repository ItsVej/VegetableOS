import { test } from "node:test";
import assert from "node:assert/strict";
import {
  mkdtempSync,
  mkdirSync,
  writeFileSync,
  readFileSync,
  existsSync,
  symlinkSync,
  rmSync,
  statSync,
  readdirSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
test("guest instructions preserve builtins, install every CLI, repeat, remove and refuse symlink traversal", () => {
  const root = mkdtempSync(join(tmpdir(), "veg-instructions-"));
  try {
    const source = readFileSync("templates/ubuntu-26.04/fleet-instructions.py", "utf8");
    const script = source
      .replace('HOME = "/home/ubuntu"', `HOME = "${root}/home/ubuntu"`)
      .replace(
        'user = pwd.getpwnam("ubuntu")',
        'user = __import__("types").SimpleNamespace(pw_uid=1234, pw_gid=5678)',
      )
      .replace(
        "os.fchown(child, *home_owner())",
        `assert home_owner() == (1234, 5678); os.fchown(child, os.getuid(), os.getgid()); pathlib.Path('${root}/ownership-called').write_text('yes')`,
      )
      .replace("os.fchown(fd, *home_owner())", "os.fchown(fd, os.getuid(), os.getgid())")
      .replaceAll("'/etc/", `'${root}/etc/`)
      .replaceAll("'/usr/", `'${root}/usr/`)
      .replaceAll("'/home/", `'${root}/home/`)
      .replaceAll("'/workspace/", `'${root}/workspace/`);
    mkdirSync(join(root, "usr/share/vegetableos"), { recursive: true });
    writeFileSync(join(root, "usr/share/vegetableos/AGENTS.md"), "BUILTIN SAFETY");
    mkdirSync(join(root, "usr/local/bin"), { recursive: true });
    for (const name of ["codex", "claude", "opencode", "grok", "agy_acp_server.par", "muse", "pi"])
      writeFileSync(join(root, "usr/local/bin", name), "");
    const config = {
      agents: "OWNER GUIDANCE",
      skills: [
        {
          name: "review",
          commit: "a".repeat(40),
          enabled: true,
          files: { "SKILL.md": "A skill", "nested/file": "hello" },
        },
      ],
    };
    const run = () =>
      spawnSync("python3", ["-c", script], { input: JSON.stringify(config), encoding: "utf8" });
    const instructionPaths = [
      "workspace/AGENTS.md",
      "home/ubuntu/AGENTS.md",
      "home/ubuntu/.codex/AGENTS.md",
      "home/ubuntu/.claude/CLAUDE.md",
      "home/ubuntu/.config/opencode/AGENTS.md",
      "home/ubuntu/.gemini/GEMINI.md",
      "home/ubuntu/.veg-grok/AGENTS.md",
      "home/ubuntu/.veg-muse/config/muse/AGENTS.md",
      "home/ubuntu/.veg-pi/AGENTS.md",
    ];
    for (let i = 0; i < 2; i++) {
      const result = run();
      assert.equal(result.status, 0, result.stderr);
      for (const path of instructionPaths) {
        assert.equal(
          readFileSync(join(root, path), "utf8"),
          "BUILTIN SAFETY\n\n## Owner fleet instructions\n\nOWNER GUIDANCE",
        );
      }
      for (const path of [
        "etc/vegetableos/skills",
        "home/ubuntu/.agents/skills",
        "home/ubuntu/.codex/skills",
        "home/ubuntu/.claude/skills",
        "home/ubuntu/.config/opencode/skills",
      ]) {
        assert.equal(readFileSync(join(root, path, "fleet-review/nested/file"), "utf8"), "hello");
      }
      assert.equal(statSync(join(root, "etc/vegetableos/fleet-instructions/AGENTS.md")).mode & 0o777, 0o644);
    }
    for (const profile of [
      ".veg-grok",
      ".veg-pi",
      ".veg-muse",
      ".veg-muse/config",
      ".veg-muse/config/muse",
    ]) {
      assert.equal(statSync(join(root, "home/ubuntu", profile)).mode & 0o777, 0o700);
    }
    // A guest-controlled malformed harness file must not prevent instruction
    // delivery/startup, and missing template binaries must be visible warnings.
    assert.ok(JSON.parse(run().stdout).warnings.some((w) => w.includes("MCP")));
    writeFileSync(join(root, "usr/local/bin/veg-guest"), "#!/bin/sh\n", { mode: 0o755 });
    const broken = join(root, "home/ubuntu/.codex/config.toml");
    writeFileSync(broken, "broken [");
    const warned = run();
    assert.equal(warned.status, 0, warned.stderr);
    assert.ok(JSON.parse(warned.stdout).warnings.some((w) => w.includes("MCP")));
    assert.equal(readFileSync(broken, "utf8"), "broken [");
    assert.ok(readFileSync(join(root, "workspace/AGENTS.md"), "utf8").includes("OWNER GUIDANCE"));
    assert.equal(
      readFileSync(join(root, "etc/vegetableos/skills/fleet-review/nested/file"), "utf8"),
      "hello",
    );
    for (const [path, content] of [
      ["home/ubuntu/.claude.json", "[".repeat(200000)],
      ["home/ubuntu/.codex/config.toml", `a=${"[".repeat(200000)}`],
    ]) {
      writeFileSync(join(root, path), content);
      const nested = run();
      assert.equal(nested.status, 0, nested.stderr);
      assert.ok(JSON.parse(nested.stdout).warnings.some((w) => w.includes("MCP")));
      assert.equal(readFileSync(join(root, path), "utf8"), content);
    }
    rmSync(join(root, "workspace/AGENTS.md"));
    writeFileSync(join(root, "workspace/REPOSITORY-RULES.md"), "REPOSITORY SYMLINK");
    symlinkSync("REPOSITORY-RULES.md", join(root, "workspace/AGENTS.md"));
    assert.equal(run().status, 0);
    assert.equal(readFileSync(join(root, "workspace/AGENTS.md"), "utf8"), "REPOSITORY SYMLINK");
    rmSync(join(root, "workspace/AGENTS.md"));
    mkdirSync(join(root, "workspace/AGENTS.md"));
    writeFileSync(join(root, "workspace/AGENTS.md/kept"), "keep me");
    rmSync(join(root, "home/ubuntu/.agents/skills/fleet-review"));
    mkdirSync(join(root, "home/ubuntu/.agents/skills/fleet-review"));
    rmSync(join(root, "workspace/CLAUDE.md"));
    writeFileSync(join(root, "workspace/CLAUDE.md"), "REPOSITORY CLAUDE");
    assert.equal(run().status, 0);
    // Repository-owned workspace guidance is never displaced or replaced.
    assert.equal(readFileSync(join(root, "workspace/AGENTS.md/kept"), "utf8"), "keep me");
    assert.equal(readFileSync(join(root, "workspace/CLAUDE.md"), "utf8"), "REPOSITORY CLAUDE");
    assert.equal(
      readdirSync(join(root, "workspace")).some((n) => n.startsWith(".veg-displaced-")),
      false,
    );
    // A file displaced by an earlier release is restored in place of the managed link.
    rmSync(join(root, "workspace/AGENTS.md"), { recursive: true });
    rmSync(join(root, "workspace/CLAUDE.md"));
    assert.equal(run().status, 0);
    writeFileSync(join(root, "workspace/.veg-displaced-1-CLAUDE.md"), "OLD REPOSITORY CLAUDE");
    assert.equal(run().status, 0);
    assert.equal(readFileSync(join(root, "workspace/CLAUDE.md"), "utf8"), "OLD REPOSITORY CLAUDE");
    rmSync(join(root, "workspace/CLAUDE.md"));
    assert.equal(statSync(join(root, "home/ubuntu/.agents/skills")).uid, process.getuid());
    assert.equal(readFileSync(join(root, "ownership-called"), "utf8"), "yes");
    config.workspace_agents = { "node/demo": "WORKSPACE GUIDANCE" };
    assert.equal(run().status, 0);
    for (const path of instructionPaths) {
      assert.equal(
        readFileSync(join(root, path), "utf8"),
        "BUILTIN SAFETY\n\n## Owner fleet instructions\n\nOWNER GUIDANCE\n\n## Owner workspace instructions\n\nWORKSPACE GUIDANCE",
      );
    }
    config.workspace_agents = {};
    assert.equal(run().status, 0);
    assert.equal(
      readFileSync(join(root, "workspace/AGENTS.md"), "utf8"),
      "BUILTIN SAFETY\n\n## Owner fleet instructions\n\nOWNER GUIDANCE",
    );
    config.skills = [];
    assert.equal(run().status, 0);
    assert.equal(existsSync(join(root, "home/ubuntu/.agents/skills/fleet-review")), false);
    rmSync(join(root, "home/ubuntu/.codex"), { recursive: true });
    symlinkSync(join(root, "usr/share"), join(root, "home/ubuntu/.codex"));
    const refused = run();
    assert.equal(refused.status, 0, refused.stderr);
    assert.match(refused.stdout, /unavailable/);
    assert.equal(existsSync(join(root, "usr/share/AGENTS.md")), false);
    assert.equal(existsSync(join(root, "usr/share/skills")), false);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
