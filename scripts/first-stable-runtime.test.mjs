import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

test("retirement stops and masks services while retaining existing data", () => {
  const root = mkdtempSync(join(tmpdir(), "veg-retire-"));
  try {
    const log = join(root, "calls");
    const retained = join(root, "repository");
    writeFileSync(retained, "unpushed owner work");
    writeFileSync(
      join(root, "systemctl"),
      '#!/bin/sh\nprintf "%s\\n" "$*" >> "$VEG_TEST_LOG"\nif [ "$1" = list-units ]; then printf "%s\\n" "veg-publisher@demo.service loaded active running Publisher"; fi\n',
      { mode: 0o755 },
    );
    execFileSync("/bin/sh", [resolve("image/rootfs/usr/libexec/veg-retire-features")], {
      env: { ...process.env, PATH: `${root}:${process.env.PATH}`, VEG_TEST_LOG: log },
    });
    const calls = readFileSync(log, "utf8");
    for (const unit of ["veg-publisher@demo.service", "veg-vej.service", "garm.service"]) {
      assert.ok(calls.includes(`disable --now ${unit}\n`));
      assert.ok(calls.includes(`mask ${unit}\n`));
    }
    assert.equal(readFileSync(retained, "utf8"), "unpushed owner work");
    assert.ok(calls.endsWith("daemon-reload\n"));
  } finally {
    rmSync(root, { recursive: true });
  }
});
