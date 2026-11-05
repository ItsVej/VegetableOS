import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { test } from "node:test";
const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");
const audit = JSON.parse(read("image/checks/node-control-effects.json"));
const unit = read("image/rootfs/usr/lib/systemd/system/vegetableos-node-control@.service");
test("audited filesystem writes are bounded and block-device access is explicit", () => {
  const roots = unit
    .match(/^ReadWritePaths=(.*)$/m)[1]
    .split(" ")
    .map((p) => p.replace(/^-/, ""));
  const readonly = unit
    .match(/^ReadOnlyPaths=(.*)$/m)[1]
    .split(" ")
    .map((p) => p.replace(/^-/, ""));
  assert.equal(
    unit.match(/^ReadOnlyPaths=.*$/m)[0],
    "ReadOnlyPaths=/etc/ssh/sshd_config -/etc/ssh/sshd_config.d -/etc/ssh/vegetableos-owner.keys -/etc/ssh/vegetableos-jump.keys -/etc/ssh/ssh_host_rsa_key -/etc/ssh/ssh_host_ecdsa_key -/etc/ssh/ssh_host_ed25519_key",
  );
  for (const [verb, effects] of Object.entries(audit.verbs)) {
    for (const path of effects.writes) {
      if (path.startsWith("/dev/")) {
        assert.equal(verb, "apply/repository-bind");
        assert(["/dev/mapper/control", "/dev/veg-workspaces/veg-publisher-<workspace>"].includes(path));
        assert(effects.devices.length > 0);
        assert(unit.includes("PrivateDevices=no"));
        continue;
      }
      assert(
        roots.some((r) => path === r || path.startsWith(`${r}/`)) &&
          !readonly.some((r) => path === r || path.startsWith(`${r}/`)),
        `${verb}: ${path}`,
      );
    }
  }
  assert(!roots.includes("/etc"));
  assert(!roots.includes("/var/lib"));
  assert(unit.includes("ProtectHome=yes"));
  assert(unit.includes("PrivateTmp=yes"));
  assert(unit.includes("AF_UNIX"));
  assert(unit.includes("User=root"));
  assert(!/^(SystemCallFilter|CapabilityBoundingSet|PrivateNetwork|InaccessiblePaths)=/m.test(unit));
  assert(
    read("image/rootfs/usr/lib/tmpfiles.d/vegetableos.conf").includes(
      "d /var/lib/vegetableos-egress 0755 root root - -",
    ),
  );
  assert(!/^(InaccessiblePaths|TemporaryFileSystem)=.*\/(run|var\/run)( |$|:)/m.test(unit));
});
test("closed grammar changes require updating the per-verb effects audit", () => {
  const source = read("crates/veg-node/src/control.rs");
  const grammar = source.slice(source.indexOf("pub(crate) fn validate"), source.indexOf("fn peer("));
  assert.equal(createHash("sha256").update(grammar).digest("hex"), audit.grammar_sha256);
  const quoted = (text) => [...text.matchAll(/"([a-z][a-z0-9_-]*)"/g)].map((m) => m[1]);
  const expected = new Set();
  const single = grammar.slice(grammar.indexOf("[verb]"), grammar.indexOf("[verb, body]"));
  for (const verb of quoted(single)) expected.add(verb);
  for (const [, verb] of grammar
    .slice(0, grammar.indexOf("[fleet, verb]"))
    .matchAll(/verb == "([a-z0-9_-]+)"/g))
    expected.add(verb);
  const apply = grammar.slice(
    grammar.indexOf("a.operation.kind.as_str()"),
    grammar.indexOf("// Existing fleet MCP"),
  );
  for (const kind of quoted(apply)) expected.add(`apply/${kind}`);
  expected.delete("apply");
  const fleet = grammar.slice(grammar.indexOf("[fleet, verb]"));
  for (const [, list] of fleet.matchAll(/matches!\(\s*verb.as_str\(\),([^)]*)\)/g))
    for (const verb of quoted(list)) expected.add(`fleet/${verb}`);
  for (const [, verb] of fleet.matchAll(/verb == "([a-z0-9_-]+)"/g)) expected.add(`fleet/${verb}`);
  assert.deepEqual(Object.keys(audit.verbs).sort(), [...expected].sort());
});

test("exact SSH-writing verbs map every staging, backup and temporary path", () => {
  const verbs = [
    "workspace-start",
    "workspace-stop",
    "apply/workspace-create",
    "apply/workspace-delete",
    "apply/restore",
    "apply/change-set",
    "fleet/start_work",
    "fleet/stop_work",
    "fleet/checkpoint",
  ];
  const paths = [
    "vegetableos-jump.staged",
    "sshd_config.staged",
    "vegetableos-jump.conf",
    "vegetableos-jump.previous",
    ".veg-node-<pid>",
  ].map((p) => `/etc/ssh/${p}`);
  for (const [verb, effects] of Object.entries(audit.verbs)) {
    assert.deepEqual(
      effects.writes.filter((p) => p.startsWith("/etc/ssh/")).sort(),
      verbs.includes(verb) ? [...paths].sort() : [],
      verb,
    );
  }
});

test("kernel modules and sysctl writes are boot-only effects", () => {
  for (const flag of [
    "ProtectKernelModules",
    "ProtectKernelTunables",
    "ProtectControlGroups",
    "ProtectClock",
    "ProtectHostname",
    "ProtectKernelLogs",
    "RestrictNamespaces",
  ])
    assert(unit.includes(`${flag}=yes`));
  assert.deepEqual(audit.boot_only.entrypoints, ["incus-boot", "incus-fence"]);
  for (const [verb, effects] of Object.entries(audit.verbs)) {
    assert.deepEqual(effects.kernel_modules, [], verb);
    assert.deepEqual(effects.sysctl_writes, [], verb);
    assert(!effects.writes.some((p) => /^\/(proc\/sys|sys|lib\/modules)/.test(p)), verb);
  }
  const source = read("crates/veg-node/src/net.rs");
  const boot = source.slice(source.indexOf("fn boot_kernel_with("), source.indexOf("pub fn check()"));
  assert(boot.includes('"/usr/sbin/modprobe"'));
  assert(boot.includes('"/usr/sbin/sysctl"'));
  for (const file of readdirSync(new URL("../crates/veg-node/src/", import.meta.url), { recursive: true })) {
    if (!file.endsWith(".rs")) continue;
    // Test fixtures may name forbidden commands; only production code has effects.
    const production = read(`crates/veg-node/src/${file}`).replace(
      /^#\[cfg\(test\)\]\nmod [^\n]+\{\n[\s\S]*?^\}/gm,
      "",
    );
    const outsideBoot = file === "net.rs" ? production.replace(boot, "") : production;
    assert(!/\b(modprobe|sysctl)\b/.test(outsideBoot), file);
    // Permit only the existing read forms. Any new /proc/sys use needs review,
    // including indirect writes through a path variable or a shell command.
    const withoutReads = outsideBoot
      .replace(/(?:fs|std::fs)::read_to_string\("\/proc\/sys\/[^"\n]+"\)/g, "")
      .replace(/check_forwarding\(std::path::Path::new\(\s*"\/proc\/sys\/[^"\n]+",?\s*\)\)/g, "")
      .replace(/run\(\s*"\/usr\/bin\/cat",\s*&\[&format!\("\/proc\/sys\/[^"\n]+"\)\],\s*None,?\s*\)/g, "");
    assert(!withoutReads.includes("/proc/sys"), `${file}: unreviewed kernel path access`);
  }
  assert(source.includes("fn check_forwarding("));
});

test("image units.sh control assertions run against repository units", () => {
  execFileSync("sh", ["-ec", 'fail=0; . image/checks/control-unit.sh; exit "$fail"'], {
    env: { ...process.env, UNIT_ROOT: "image/rootfs/usr/lib/systemd/system" },
  });
});
test("Assistant cannot write unrelated configuration or unit files", () => {
  const roots = unit.match(/^ReadWritePaths=(.*)$/m)[1].split(" ");
  assert(!roots.includes("/etc/vegetableos"));
  assert(!roots.includes("/etc/systemd/system"));
  assert(roots.includes("/etc/vegetableos/assistant"));
  for (const name of [
    "veg-operator-chat-channel.service",
    "veg-operator-proxy@.service",
    "veg-assistant-renew.service",
    "veg-assistant-renew.timer",
  ]) {
    assert(read(`image/rootfs/usr/lib/systemd/system/${name}`));
  }
});

test("root-only operator import upgrades the verified tunnel outside node-control", () => {
  const effects = audit.root_only["operator-access/import"];
  for (const path of ["/etc/cloudflared/config.yml", "/etc/cloudflared/ACCESS-POLICY-VERIFIED"])
    assert(effects.writes.includes(path));
  assert(effects.services.includes("try-restart vegetableos-cloudflared.service"));
  assert(
    !unit
      .match(/^ReadWritePaths=(.*)$/m)[1]
      .split(" ")
      .includes("/etc/cloudflared"),
  );
  const main = read("crates/veg-node/src/main.rs");
  assert(main.includes('["operator-access", "import"]'));
  assert(main.includes('.args(["mcp", "operator-import"])'));
  const template = read("deploy/cloudflared/fleet.yml");
  const mcp = template.split("  # BEGIN MCP\n")[1].split("  # END MCP\n")[0];
  const owner = template.split("  # BEGIN OWNER\n")[1].split("  # END OWNER\n")[0];
  assert(template.indexOf("BEGIN MCP") < template.indexOf("BEGIN OWNER"));
  assert(mcp.includes("path: ^/mcp(/.*)?$"));
  assert(mcp.includes('"{{MCP_AUD}}"'));
  assert(!owner.includes("MCP_AUD"));
  assert(owner.includes('"{{UI_AUD}}"'));
});

test("GitHub writable directory is provisioned and checked", () => {
  const line = "d /etc/vegetableos/github 0700 root root - -";
  assert(read("image/rootfs/usr/lib/tmpfiles.d/vegetableos.conf").split("\n").includes(line));
  assert(read("image/checks/units.sh").includes(`grep -qxF '${line}'`));
  const pending = "d /etc/vegetableos/github/pending 0700 root root 10m -";
  assert(read("image/rootfs/usr/lib/tmpfiles.d/vegetableos.conf").split("\n").includes(pending));
  assert(read("image/checks/units.sh").includes(`grep -qxF '${pending}'`));
});

test("Containerfile explicit enables are covered by the exact image unit baseline", () => {
  const container = read("image/Containerfile").replace(/\\\n/g, " ");
  const enabled = [...container.matchAll(/systemctl enable ([^;&]+)/g)]
    .flatMap((m) => m[1].trim().split(/\s+/))
    .sort();
  const baseline = new Set(read("image/checks/enabled-units.txt").trim().split("\n"));
  // Fedora also enables distro units by preset; compare the full explicit list,
  // and require exact equality for the VegetableOS-owned subset.
  for (const name of enabled) assert(baseline.has(name), name);
  assert.deepEqual(
    enabled.filter((n) => n.startsWith("vegetableos-")),
    [...baseline].filter((n) => n.startsWith("vegetableos-")).sort(),
  );
});
test("image T3 sandbox checks run against repository units", () => {
  execFileSync("sh", ["-ec", 'fail=0; . image/checks/t3-units.sh; exit "$fail"'], {
    env: { ...process.env, T3_UNIT_ROOT: "deploy/smokescreen" },
  });
});
