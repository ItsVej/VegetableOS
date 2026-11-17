import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");
test("Vej has an independent bounded sandbox and no default IP egress", () => {
  const unit = read("image/rootfs/usr/lib/systemd/system/veg-vej.service");
  for (const line of [
    "ExecStart=/usr/bin/veg-vej serve",
    "ProtectSystem=strict",
    "PrivateTmp=yes",
    "User=veg-vej",
    "PrivatePIDs=yes",
    "TimeoutStopSec=2s",
    "BindReadOnlyPaths=%d /etc/vegetableos/vej",
    "PrivateIPC=yes",
    "ProtectProc=invisible",
    "RestrictNamespaces=yes",
    "LoadCredential=key:/etc/vegetableos/vej/key",
    "NoNewPrivileges=yes",
    "CapabilityBoundingSet=",
    "SystemCallFilter=@system-service",
    "MemoryMax=128M",
    "TasksMax=16",
    "IPAddressDeny=any",
    "StateDirectory=vegetableos-vej",
    "RuntimeDirectoryMode=0750",
    "SupplementaryGroups=veg-hub",
  ])
    assert.ok(unit.split("\n").includes(line), line);
  assert.doesNotMatch(unit, /^IPAddressAllow=/m);
  assert.doesNotMatch(unit, /BindReadOnlyPaths=.*ledger\.sqlite/);
  assert.match(unit, /BindReadOnlyPaths=-\/var\/lib\/vegetableos-vej-spool/);
  assert.doesNotMatch(read("crates/veg-broker/src/main.rs"), /Command::new\("veg-vej"\)/);
  const service = read("crates/veg-vej/src/service.rs");
  assert.match(service, /socket_peercred/);
  assert.match(service, /cred.uid.as_raw\(\) != hub_uid/);
  assert.match(service, /from_mode\(0o660\)/);
  assert.doesNotMatch(read("image/Containerfile"), /systemctl enable veg-vej\.service/);
  assert.ok(!read("image/checks/enabled-units.txt").split("\n").includes("veg-vej.service"));
});
test("hub has no key or scoring execution and guests have no socket mount", () => {
  for (const p of ["crates/veg-hub/src/push.rs", "crates/veg-hub/src/attention.rs"])
    assert.doesNotMatch(
      read(p),
      /catch_unwind|veg_vej::(?:identifier|observe|operation|routing_config_digest)|Ledger::open/,
    );
  assert.match(read("crates/veg-vej/src/ipc.rs"), /from_millis\(250\)/);
  assert.match(read("crates/veg-vej/src/ipc.rs"), /LIMIT: usize = 16384/);
  assert.doesNotMatch(read("crates/veg-node/src/template.rs"), /vegetableos-vej|scoring.sock/);
});

test("Vej exporter writes only spool and instance journal sidecars", () => {
  const unit = read("image/rootfs/usr/lib/systemd/system/vegetableos-vej-export@.service");
  assert.match(unit, /^TimeoutStopSec=2s$/m);
  assert.match(unit, /^ReadOnlyPaths=-\/var\/lib\/vegetableos$/m);
  assert.match(unit, /^ReadWritePaths=\/var\/lib\/vegetableos-vej-spool\/%i$/m);
  assert.match(unit, /^ExecStartPre=\+\/usr\/bin\/veg-vej-export prepare %i$/m);
  for (const instance of ["node", "broker"])
    assert.ok(
      read("image/rootfs/usr/lib/tmpfiles.d/vegetableos.conf").includes(
        `d /var/lib/vegetableos-vej-spool/${instance} 0755 root root - -`,
      ),
    );
  for (const path of ["authorization", "tls", "hub-identity.pkcs8", "cliproxyapi"])
    assert.ok(unit.includes(`-/var/lib/vegetableos/${path}`));
  for (const [instance, base] of [
    ["node", "/var/lib/vegetableos"],
    ["broker", "/var/lib/vegetableos/broker"],
  ]) {
    assert.equal(
      read(`image/rootfs/usr/lib/systemd/system/vegetableos-vej-export@${instance}.service.d/journal.conf`),
      `[Service]\nReadWritePaths=-${base}/ledger.sqlite-shm\n`,
    );
  }
  const vej = read("image/rootfs/usr/lib/systemd/system/veg-vej.service");
  assert.doesNotMatch(vej, /^LoadCredential=(?:config|consent):/m);
  assert.match(vej, /InaccessiblePaths=\/etc\/vegetableos\/vej\/key/);
  for (const file of ["crates/veg-vej/src/main.rs", "crates/veg-common/src/bin/veg-vej-export.rs"])
    assert.match(read(file), /veg_common::termination::install\(\)/);
});
