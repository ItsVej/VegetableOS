import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
test("approved model route is restored at boot with store validation and ordering", () => {
  const unit = read("image/rootfs/usr/lib/systemd/system/vegetableos-model-route.service");
  for (const line of [
    "ConditionPathExists=/etc/vegetableos/broker/config.json",
    "ConditionPathExists=/var/lib/vegetableos/cliproxyapi/ready",
    "ExecCondition=/usr/libexec/vegetableos-cliproxyapi-check",
    "After=network-online.target vegetableos-incus-boot.service",
    "Before=vegetableos-update-apply.service vegetableos-update-health.service vegetableos-hub.service",
    "ConditionPathExists=!/var/lib/vegetableos/panic.json",
    "Requires=vegetableos-incus-boot.service",
    'ExecCondition=/usr/bin/jq -e ".route == \\"subscription\\" and .upstream == \\"http://127.0.0.1:8317\\"" /etc/vegetableos/broker/config.json',
    "Type=oneshot",
    "User=root",
    "WantedBy=multi-user.target",
    "ExecStart=/usr/bin/systemctl start cliproxyapi.service",
    "ExecStart=/usr/bin/systemctl start veg-broker.service",
  ]) {
    assert.ok(unit.split("\n").includes(line), line);
    for (const check of ["units", "cliproxyapi"]) {
      assert.ok(read(`image/checks/${check}.sh`).includes(`'${line}'`), `${check}: ${line}`);
    }
  }
  assert.match(
    read("image/Containerfile").replace(/\\\n/g, " "),
    /systemctl enable[^;\n]*\bvegetableos-model-route\.service\b/,
  );
  assert.ok(unit.indexOf("start cliproxyapi.service") < unit.indexOf("start veg-broker.service"));
  assert.ok(read("image/checks/enabled-units.txt").split("\n").includes("vegetableos-model-route.service"));
  assert.ok(
    read("image/rootfs/usr/lib/systemd/system-preset/40-vegetableos.preset").includes(
      "enable vegetableos-model-route.service",
    ),
  );
  assert.ok(!read("deploy/cliproxyapi/cliproxyapi.container").includes("\n[Install]"));
  assert.ok(!read("image/rootfs/usr/lib/systemd/system/veg-broker.service").includes("\n[Install]"));
});
