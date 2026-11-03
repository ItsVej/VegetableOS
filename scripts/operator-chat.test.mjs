import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

test("Operator chat channel refuses configuration and keeps ingress auth on the host", () => {
  execFileSync("python3", ["crates/veg-hub/operator-chat/test_channel.py"], { stdio: "pipe" });
});

test("operator units run the netlink-using operator-check outside their sandbox", () => {
  for (const unit of ["veg-operator-chat-channel.service", "veg-operator-proxy@.service"]) {
    const text = readFileSync(`image/rootfs/usr/lib/systemd/system/${unit}`, "utf8");
    // RestrictAddressFamilies excludes AF_NETLINK; ip/nft need it, so the check must use "+".
    assert.match(text, /^After=.*vegetableos-incus-boot.service/m, unit);
    assert.match(text, /^RestartSec=15s$/m, unit);
    assert.match(text, /^StartLimitIntervalSec=0$/m, unit);
    assert.match(text, /^ExecCondition=\+\/usr\/bin\/veg-node operator-check$/m, unit);
  }
});

test("Assistant renewal retries skipped adapters shortly after boot", () => {
  const timer = readFileSync("image/rootfs/usr/lib/systemd/system/veg-assistant-renew.timer", "utf8");
  assert.match(timer, /^OnBootSec=30s$/m);
  assert.match(timer, /^OnUnitActiveSec=5min$/m);
});

test("shipped Assistant scripts match their tested source copies", () => {
  for (const [source, shipped] of [
    ["crates/veg-hub/operator-chat/channel.py", "veg-operator-chat-channel"],
    ["recipes/opencode-operator/host-proxy.py", "veg-operator-host-proxy"],
  ])
    assert.deepEqual(readFileSync(`image/rootfs/usr/libexec/${shipped}`), readFileSync(source));
});
