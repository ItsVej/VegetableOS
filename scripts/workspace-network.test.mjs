import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
test("routing follows grants, supports VLAN/bond uplinks and leaves other guests disabled", () => {
  const root = mkdtempSync(join(tmpdir(), "veg-routing-"));
  try {
    for (const name of [
      "bond0",
      "eth0",
      "eth0.123",
      "wlan0",
      "lo",
      "vegbr-op",
      "vegbr-ci",
      "ws-demo",
      "docker0",
    ])
      mkdirSync(join(root, "net", name), { recursive: true });
    const helper = readFileSync("image/rootfs/usr/libexec/vegetableos-workspace-routing", "utf8");
    const fake = join(root, "sysctl");
    const settings = join(root, "settings");
    const node = join(root, "veg-node");
    const log = join(root, "writes");
    writeFileSync(fake, `#!/bin/sh\nprintf '%s\\n' "$*" >> '${log}'\n`, { mode: 0o700 });
    writeFileSync(node, `#!/bin/sh\ntest "$1" = workspace-forwarding && cat '${settings}'\n`, {
      mode: 0o700,
    });
    const script = join(root, "run");
    writeFileSync(
      script,
      helper
        .replaceAll("/sys/class/net", join(root, "net"))
        .replaceAll("/usr/sbin/sysctl", fake)
        .replaceAll("/usr/bin/veg-node", node),
    );
    for (const [peers, lan, internet] of [
      [false, false, false],
      [true, false, false],
      [false, true, false],
      [false, false, true],
      [false, false, false],
    ]) {
      writeFileSync(settings, `${Number(peers || lan || internet)} ${Number(lan || internet)}\n`);
      writeFileSync(log, "");
      execFileSync("/usr/bin/bash", [script]);
      assert.deepEqual(readFileSync(log, "utf8").trim().split("\n"), [
        `-w net.ipv4.conf.vegbr-ws.forwarding=${Number(peers || lan || internet)}`,
        ...["bond0", "eth0", "eth0.123", "wlan0"].map(
          (name) => `-w net/ipv4/conf/${name}/forwarding=${Number(lan || internet)}`,
        ),
      ]);
    }
    assert(
      readFileSync(
        "image/rootfs/usr/lib/systemd/system/vegetableos-workspace-routing.service",
        "utf8",
      ).includes("ExecStart=/usr/libexec/vegetableos-workspace-routing"),
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
test("T3 Connect uses the provisioned /32 on-link default route", (t) => {
  try {
    execFileSync("unshare", ["-rn", "ip", "link", "show"], { stdio: "ignore" });
  } catch {
    t.skip("isolated network namespace unavailable");
    return;
  }
  const root = mkdtempSync(join(tmpdir(), "veg-t3-routing-"));
  try {
    let script = readFileSync("templates/ubuntu-26.04/t3-connect.sh", "utf8");
    // Confine guest filesystem/service operations to a fixture; every ip command
    // remains real and runs only inside the new network namespace.
    script = script
      .replaceAll("/home/ubuntu", join(root, "home/ubuntu"))
      .replaceAll("/etc/", `${root}/etc/`)
      .replaceAll("-o ubuntu -g ubuntu", "");
    const fixture = join(root, "provision");
    writeFileSync(fixture, script);
    execFileSync(
      "unshare",
      [
        "-rn",
        "/usr/bin/bash",
        "-euc",
        `
      systemctl() { :; }; export -f systemctl
      loginctl() { :; }; export -f loginctl
      ip link add d0 type dummy
      ip link set d0 up
      ip address add 10.231.2.3/32 dev d0
      ip route add default via 10.231.0.1 dev d0 onlink
      bash "$1" enable </dev/null
      ip -json route get 198.41.192.1
      ip -json route get 198.41.200.1
      bash "$1" disable </dev/null
    `,
        "test",
        fixture,
      ],
      { stdio: "pipe" },
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
