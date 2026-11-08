import assert from "node:assert/strict";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

test("the image broker check accepts keyless-node mounts and still rejects missing credentials fencing", () => {
  const checks = readFileSync("image/checks/units.sh", "utf8");
  const block = checks.match(/for setting in 'After=network.target incus.service'[\s\S]*?\ndone/)?.[0];
  assert.ok(block);
  const directory = mkdtempSync(join(tmpdir(), "veg-fleet-image-"));
  const unit = join(directory, "broker.service");
  const original = readFileSync("image/rootfs/usr/lib/systemd/system/veg-broker.service", "utf8");
  const run = () =>
    spawnSync(
      "sh",
      [
        "-c",
        `fail=0\n${block.replaceAll("/usr/lib/systemd/system/veg-broker.service", '"$VEG_TEST_UNIT"')}\nexit "$fail"`,
      ],
      { env: { ...process.env, VEG_TEST_UNIT: unit } },
    ).status;
  try {
    writeFileSync(unit, original);
    assert.equal(run(), 0);
    writeFileSync(unit, original.replace(" -/var/lib/vegetableos/cliproxyapi/broker-key", ""));
    assert.notEqual(run(), 0);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test("the image ingress check catches the role and socket-group startup regressions", () => {
  const checks = readFileSync("image/checks/units.sh", "utf8");
  const block = checks.match(/for setting in 'User=root' 'Group=veg-hub'[\s\S]*?\ndone/)?.[0];
  assert.ok(block);
  const directory = mkdtempSync(join(tmpdir(), "veg-fleet-ingress-image-"));
  const unit = join(directory, "ingress.service");
  const original = readFileSync(
    "image/rootfs/usr/lib/systemd/system/vegetableos-model-ingress.service",
    "utf8",
  );
  const run = () =>
    spawnSync(
      "sh",
      [
        "-c",
        `fail=0\n${block.replaceAll("/usr/lib/systemd/system/vegetableos-model-ingress.service", '"$VEG_TEST_UNIT"')}\nexit "$fail"`,
      ],
      { env: { ...process.env, VEG_TEST_UNIT: unit } },
    ).status;
  try {
    writeFileSync(unit, original);
    assert.equal(run(), 0);
    for (const broken of [
      original.replace("Group=veg-hub\n", ""),
      original.replace(" /etc/vegetableos/broker /etc/vegetableos/role", " /etc/vegetableos/broker"),
    ]) {
      writeFileSync(unit, broken);
      assert.notEqual(run(), 0);
    }
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
