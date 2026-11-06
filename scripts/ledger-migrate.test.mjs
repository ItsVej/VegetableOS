import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = (path) => readFileSync(path, "utf8");
const units = "image/rootfs/usr/lib/systemd/system/";
test("boot migration is enabled and precedes ledger readers", () => {
  const unit = read(units + "vegetableos-ledger-migrate.service");
  assert.match(unit, /^ExecStart=\/usr\/bin\/veg-node ledger migrate$/m);
  assert.match(unit, /^Type=oneshot$/m);
  assert.match(unit, /^DefaultDependencies=no$/m);
  assert.match(unit, /^RemainAfterExit=yes$/m);
  const before = [...unit.matchAll(/^Before=(.+)$/gm)].flatMap((m) => m[1].split(" "));
  for (const name of [
    "vegetableos-vej-export-node.timer",
    "vegetableos-vej-export-broker.timer",
    "vegetableos-ledger-export.timer",
    "vegetableos-node-control.socket",
    "vegetableos-node-tenant.socket",
    "vegetableos-fleet-agent.service",
  ])
    assert.ok(before.includes(name), name);
  for (const name of [
    "vegetableos-node-control.socket",
    "vegetableos-node-tenant.socket",
    "vegetableos-fleet-agent.service",
    "vegetableos-ledger-export.service",
    "vegetableos-vej-export@.service",
  ]) {
    const reader = read(units + name);
    const exporter = name.includes("export");
    assert.match(
      reader,
      exporter
        ? /^Requires=vegetableos-ledger-migrate.service$/m
        : /^Wants=vegetableos-ledger-migrate.service$/m,
    );
    if (!exporter) assert.doesNotMatch(reader, /^Requires=.*vegetableos-ledger-migrate.service/m);
    assert.match(reader, /^After=vegetableos-ledger-migrate.service$/m);
  }
  assert.match(read("image/Containerfile"), /systemctl enable [^\n]*vegetableos-ledger-migrate.service/);
  assert.ok(
    read("image/checks/enabled-units.txt").split("\n").includes("vegetableos-ledger-migrate.service"),
  );
});

test("image migration checks identify missing settings and readers", () => {
  const check = read("image/checks/units.sh");
  assert.ok(check.includes('echo "ledger migration missing $setting"'));
  assert.ok(check.includes('echo "$reader missing $setting"'));
  assert.ok(check.includes('echo "ledger migration must be enabled"'));
});
