import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import test from "node:test";

test("provider sign-in preserves active adapter configuration and readiness", () => {
  for (const active of [true, false]) {
    const root = mkdtempSync(join(homedir(), ".cache/veg-login-test-"));
    try {
      const store = join(root, "store");
      const bin = join(root, "bin");
      mkdirSync(join(store, "auth"), { recursive: true });
      mkdirSync(bin);
      const executable = (name, text) => {
        const path = join(bin, name);
        writeFileSync(path, `#!/bin/sh\n${text}\n`);
        chmodSync(path, 0o755);
        return path;
      };
      executable("id", "echo 0");
      executable(
        "systemctl",
        'printf "%s\\n" "$*" >> "$VOB_CALLS"\nif [ "$1" = is-active ]; then [ "$VOB_ACTIVE" = yes ]; else exit 0; fi',
      );
      const checker = executable("check", "exit 0");
      const config = join(store, "config.json");
      const ready = join(store, "ready");
      writeFileSync(join(store, "broker-key"), "a".repeat(64));
      writeFileSync(join(store, "auth/fixture.json"), "{}");
      if (active) {
        writeFileSync(config, "existing active configuration");
        writeFileSync(ready, "existing readiness");
      }
      const template = join(root, "template.json");
      writeFileSync(template, JSON.stringify({ access: { "api-keys": [] } }));
      const script = join(root, "login.sh");
      writeFileSync(
        script,
        readFileSync("deploy/cliproxyapi/login.sh", "utf8")
          .replaceAll("/var/lib/vegetableos/cliproxyapi", store)
          .replaceAll("/usr/share/vegetableos/cliproxyapi/config.json", template)
          .replaceAll("/usr/libexec/vegetableos-cliproxyapi-check", checker),
      );
      const calls = join(root, "calls");
      for (const phase of ["prepare", "finish"]) {
        const result = spawnSync("/bin/sh", [script, phase], {
          env: { PATH: `${bin}:/usr/bin:/bin`, VOB_ACTIVE: active ? "yes" : "no", VOB_CALLS: calls },
          encoding: "utf8",
        });
        assert.equal(result.status, 0, result.stderr);
        if (phase === "prepare") {
          assert.equal(existsSync(ready), active);
          if (active) assert.equal(readFileSync(config, "utf8"), "existing active configuration");
          else
            assert.deepEqual(JSON.parse(readFileSync(config, "utf8")), {
              access: { "api-keys": ["a".repeat(64)] },
            });
        }
      }
      assert.equal(readFileSync(calls, "utf8").includes("stop"), false);
      assert.equal(readFileSync(calls, "utf8").includes("start"), false);
      assert.equal(existsSync(ready), true);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
});
