import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync, writeFileSync, mkdtempSync, mkdirSync, statSync, rmSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";

mkdirSync(path.resolve("target"), { recursive: true });

// The Rust string-array constants are also valid JSON apart from trailing commas.
function rustHosts(rust, name) {
  const array = rust.match(new RegExp(`const\\s+${name}\\s*:[^=]+=[\\s]*(\\[[^\\]]+\\])`))?.[1];
  assert.ok(array, `missing Rust ${name} policy`);
  return JSON.parse(array.replace(/,\s*]/g, "]"));
}

test("T3 service environment is exact, idempotent and removed on disable", () => {
  const root = mkdtempSync(path.resolve("target/t3-env-"));
  try {
    const env = readFileSync("templates/ubuntu-26.04/t3-service.env", "utf8");
    assert.equal(
      env,
      "NODE_USE_ENV_PROXY=1\nHTTPS_PROXY=http://10.231.0.1:4750\nHTTP_PROXY=http://10.231.0.1:4750\nNO_PROXY=localhost,127.0.0.1,::1\nT3CODE_TELEMETRY_ENABLED=false\nTUNNEL_TRANSPORT_PROTOCOL=http2\n",
    );
    let script = readFileSync("templates/ubuntu-26.04/t3-connect.sh", "utf8")
      .replaceAll("/home/ubuntu", `${root}/home`)
      .replaceAll("/etc/systemd", `${root}/etc/systemd`)
      .replaceAll("/etc/profile.d", `${root}/etc/profile.d`)
      .replaceAll("-o ubuntu -g ubuntu", "");
    script = `ip() { echo "$*" >> "${root}/routes"; }; systemctl() { :; }; loginctl() { :; };\n` + script;
    mkdirSync(`${root}/etc`, { recursive: true });
    const run = (action) => execFileSync("bash", ["-ec", script, "--", action], { input: env });
    // Starting a legacy workspace adds no route or resolver requirement.
    run("disable");
    assert.throws(() => statSync(`${root}/routes`));
    run("enable");
    const file = `${root}/home/.t3/service.env`;
    assert.equal(readFileSync(file, "utf8"), env);
    assert.equal(
      readFileSync(`${root}/etc/systemd/resolved.conf.d/vegetableos-t3.conf`, "utf8"),
      "[Resolve]\nDNS=10.231.0.1:5354\nDomains=~argotunnel.com\nFallbackDNS=\n",
    );
    execFileSync("bash", ["-n", `${root}/etc/profile.d/vegetableos-t3-connect.sh`]);
    const before = statSync(file);
    run("enable");
    assert.equal(statSync(file).ino, before.ino);
    assert.equal(statSync(file).mtimeMs, before.mtimeMs);
    assert.equal(statSync(file).mode & 0o777, 0o600);
    // The /32 guest already has an on-link default route; enabling T3 must
    // not try to install off-link gateway routes of its own.
    assert.throws(() => statSync(`${root}/routes`));
    run("disable");
    assert.throws(() => statSync(file));
    assert.equal(
      readFileSync(`${root}/routes`, "utf8"),
      "route del 198.41.192.0/24\nroute del 198.41.200.0/24\n",
    );
    run("disable");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("proxy T3 hosts exactly match the approved Rust policy", () => {
  const rust = readFileSync("crates/veg-node/src/t3_connect.rs", "utf8");
  const guard = readFileSync("deploy/smokescreen/guard.py", "utf8");
  for (const [constant, pattern] of [
    ["HOSTS", /allowed = allowed \+ \[(.*?)\]/g],
    ["INSTALL", /allowed \+= \[(.*?)\]/g],
  ]) {
    const expected = rustHosts(rust, constant).sort();
    const actual = [...guard.matchAll(pattern)]
      .flatMap((m) => [...m[1].matchAll(/'([^']+)'/g)].map((v) => v[1]))
      .sort();
    assert.deepEqual(actual, expected);
  }
});

test("approval summary names every signed T3 host and edge prefix", () => {
  const rust = readFileSync("crates/veg-node/src/t3_connect.rs", "utf8");
  const card = readFileSync("apps/ui/src/components/approval.tsx", "utf8");
  const expectedHosts = [];
  for (const constant of ["HOSTS", "INSTALL"]) {
    expectedHosts.push(...rustHosts(rust, constant));
  }
  const edges = JSON.parse(rust.match(/"edges"\s*:\s*(\[[^\]]+\])/)[1]);
  const summary = card.match(/const T3_NETWORK_ACCESS =\s*"([^"]+)";/)[1];
  assert.deepEqual(
    [...summary.matchAll(/\b(?:[a-z0-9-]+\.)+[a-z]{2,}\b/g)].map((m) => m[0]).sort(),
    expectedHosts.sort(),
  );
  assert.deepEqual(
    [...summary.matchAll(/\b(?:[0-9]+\.){3}[0-9]+\/[0-9]+/g)].map((m) => m[0]).sort(),
    edges.sort(),
  );
});
