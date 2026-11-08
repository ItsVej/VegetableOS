import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("broker guest endpoint preserves peers and survives delayed bridge creation", () => {
  const unit = readFileSync("image/rootfs/usr/lib/systemd/system/veg-broker.service", "utf8");
  const values = (key) =>
    unit
      .split("\n")
      .filter((line) => line.startsWith(`${key}=`))
      .map((line) => line.slice(key.length + 1));
  assert.ok(values("BindReadOnlyPaths").includes("-/etc/vegetableos/egress/workspaces/network"));
  assert.deepEqual(values("IPAddressAllow"), ["localhost", "10.231.0.0/16"]);
  assert.deepEqual(values("IPAddressDeny"), ["any"]);
  assert.deepEqual(values("After"), ["network.target incus.service", "vegetableos-node-tenant.socket"]);
  assert.deepEqual(values("StartLimitIntervalSec"), ["0"]);
  assert.deepEqual(values("Restart"), ["on-failure"]);
  assert.deepEqual(values("RestartSec"), ["2s"]);
  const doc = readFileSync("docs/operations/broker.md", "utf8");
  const config = JSON.parse(doc.match(/```json\n([\s\S]*?)\n```/)[1]);
  assert.equal(config.listen, "10.231.0.1:8444");
  assert.equal(config.guest_bridge_address, "10.231.0.1");
  const constants = readFileSync("crates/veg-common/src/egress.rs", "utf8");
  assert.match(constants, /BROKER_PORT: u16 = 8444/);
});
