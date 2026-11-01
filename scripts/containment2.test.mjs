import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";

test("Codex launcher refusals, positional prompts and environment scrubbing", () => {
  execFileSync("python3", ["templates/ubuntu-26.04/test_codex.py"]);
});

test("egress cleanup runs before the composed containment-2 fixture", () => {
  const source = readFileSync("xtask/itest/egress.sh", "utf8");
  const cleanup = source.slice(source.indexOf("cleanup() ("), source.indexOf("trap 'cleanup;"));
  // Dry-run the real cleanup body: no root, Incus, sysctl or network changes.
  const output = execFileSync(
    "bash",
    [
      "-ec",
      `${cleanup}
    ip() { echo "ip $*"; }
    incus() { echo "incus $*"; }
    sysctl() { echo "sysctl $*"; }
    alpha_ip=10.231.0.2 v6_disabled=1 v6_addr_gen=1
    cleanup
    echo CONTAINMENT-2-START
  `,
    ],
    { encoding: "utf8" },
  );
  for (const change of [
    "addr del 10.9.0.1",
    "addr del 169.254.169.254",
    "addr del fd42:231::1",
    "disable_ipv6=1",
    "security.ipv6_filtering=true",
    "stop ws-alpha",
    "start ws-alpha",
  ]) {
    assert.ok(output.includes(change), change);
  }
  assert.ok(source.indexOf("\ncleanup\n") < source.indexOf("echo EGRESS-SUITE-COMPLETE"));
  assert.ok(source.includes('test -z "$(ip route show default)"'));
  assert.ok(output.endsWith("CONTAINMENT-2-START\n"));
});
