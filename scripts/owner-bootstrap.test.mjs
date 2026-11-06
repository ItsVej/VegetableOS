import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("bootstrap restarts failures and retires without write access to /etc", () => {
  const unit = readFileSync(
    new URL("../image/rootfs/usr/lib/systemd/system/vegetableos-owner-bootstrap.service", import.meta.url),
    "utf8",
  );
  assert.match(unit, /^Restart=on-failure$/m);
  assert.match(unit, /^RestartSec=5$/m);
  assert.match(unit, /^ConditionPathExists=\/var\/lib\/vegetableos\/owner-bootstrap.json$/m);
  assert.match(unit, /^ConditionPathExists=\/etc\/vegetableos\/owner-access.json$/m);
  assert.match(unit, /^ProtectSystem=strict$/m);
  assert.deepEqual(
    unit.split("\n").filter((line) => line.startsWith("ReadWritePaths=")),
    ["ReadWritePaths=/var/lib/vegetableos /var/lib/vegetableos-hub-public"],
  );
});
