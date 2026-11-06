import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, mkdtempSync, writeFileSync, mkdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
const script = readFileSync(new URL("../templates/ubuntu-26.04/t3-login.sh", import.meta.url), "utf8");
test("guest login runs as a bounded systemd user unit and preserves failure status", () => {
  const root = mkdtempSync(join(tmpdir(), "veg-t3-"));
  try {
    mkdirSync(join(root, ".t3/runtime/versions/0.1.6"), { recursive: true });
    writeFileSync(join(root, ".t3/service.env"), "NODE_USE_ENV_PROXY=1\n");
    writeFileSync(join(root, ".t3/runtime/versions/0.1.6/.install-complete"), "0.1.6\n");
    const binary = join(root, ".t3/runtime/versions/0.1.6/t3");
    const body = script
      .slice(script.indexOf("/bin/bash -ec '") + 15, script.lastIndexOf("'"))
      .replaceAll("/home/ubuntu", root)
      .replaceAll("'\\''", "'");
    for (const stage of ["login", "up"])
      for (const exit of [0, 1]) {
        writeFileSync(
          binary,
          `#!/bin/sh\n[ "$NODE_USE_ENV_PROXY" = 1 ] || exit 99\n[ "$*" = '${stage === "login" ? "connect login --headless" : "up --connect --no-lan --yes"}' ] || exit 98\nprintf 'Code: BCDF-GHJK\\n'\nexit ${exit}\n`,
          { mode: 0o700 },
        );
        const result = spawnSync("/bin/bash", ["-ec", body, "--", stage], { encoding: "utf8" });
        assert.equal(result.status, exit, result.stderr);
        if (stage === "login") assert.match(result.stdout, /Code: BCDF-GHJK/);
      }
    assert.match(script, /--user.*--pipe.*--wait.*--collect/);
    assert.match(script, /RuntimeMaxSec=600/);
  } finally {
    rmSync(root, { recursive: true });
  }
});

test("login daemon permits host runtime downloads and its nftables panic check", () => {
  const unit = readFileSync(
    new URL("../image/rootfs/usr/lib/systemd/system/vegetableos-t3-login.service", import.meta.url),
    "utf8",
  );
  assert.match(unit, /^RestrictAddressFamilies=AF_UNIX AF_NETLINK AF_INET AF_INET6$/m);
  assert.match(unit, /^CapabilityBoundingSet=CAP_NET_ADMIN$/m);
  assert.match(unit, /^ProtectSystem=strict$/m);
  assert.match(unit, /^PrivateDevices=yes$/m);
});
