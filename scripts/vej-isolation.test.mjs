import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
const root = new URL("../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");
const forbidden =
  /\bveg_vej\b|\b(?:vej|attention|scoring)\b\s*(?:::|as\b|[},;])|\.\s*(?:cached_probability|observe_operation|routing_config_digest)\s*\(/;
function checkTree(path) {
  for (const entry of readdirSync(new URL(path, root), { withFileTypes: true })) {
    const name = `${path}/${entry.name}`;
    if (entry.isDirectory()) checkTree(name);
    else if (name.endsWith(".rs")) assert.doesNotMatch(read(name), forbidden, name);
  }
}
test("passkey verification and node apply have no dependency on scoring or attention", () => {
  checkTree("crates/veg-common/src/authz");
  checkTree("crates/veg-hub/src/fleet_mcp");
  for (const path of [
    "crates/veg-node/src/snapshot.rs",
    "crates/veg-node/src/approval_actions.rs",
    "crates/veg-node/src/admission.rs",
    "crates/veg-hub/src/authz.rs",
    "crates/veg-hub/src/privilege.rs",
    "crates/veg-hub/src/owner.rs",
    "crates/veg-node/src/approve.rs",
    "crates/veg-node/src/control.rs",
    "crates/veg-node/src/changes.rs",
    "crates/veg-node/src/changes_runtime.rs",
    "crates/veg-node/src/panic.rs",
    "crates/veg-broker/src/tenant.rs",
    "crates/veg-broker/src/egress.rs",
    "crates/veg-broker/src/lib.rs",
  ]) {
    // A module declaration exposes the collector but cannot call it from policy.
    assert.doesNotMatch(read(path), forbidden, path);
  }
});
test("hub approval forwards the unchanged canonical assertion without scoring", () => {
  const source = read("crates/veg-hub/src/api/mod.rs");
  const approve = source.slice(
    source.indexOf("async fn approve("),
    source.indexOf("async fn", source.indexOf("async fn approve(") + 1),
  );
  assert.ok(approve.length > 100);
  assert.doesNotMatch(approve, forbidden);
  assert.match(approve, /relay_approval\(s, a\.operation, canonical\)/);
  const relay = source.slice(source.indexOf("async fn relay_approval("), source.indexOf("async fn prepare("));
  assert.doesNotMatch(relay, forbidden);
  assert.match(relay, /vec!\["apply"\.into\(\), canonical\.to_string\(\)\]/);
  assert.ok(source.includes("let mut rows = inbox.requests.clone()"));
});
test("attention module cannot invoke authorization or execution", () => {
  assert.match(read("Cargo.toml").replace(/#.*$/gm, ""), /^panic\s*=\s*"abort"\s*$/m);
  assert.doesNotMatch(
    read("crates/veg-hub/src/attention.rs"),
    /::(?:consume|consume_checked|verify_sign_in|apply)\s*\(|Command::|\.parameters/,
  );
});

test("cargo graph isolates scoring; only notification modules import it in hub", () => {
  const metadata = JSON.parse(
    execFileSync("cargo", ["metadata", "--all-features", "--offline", "--locked", "--format-version=1"], {
      cwd: root,
      encoding: "utf8",
      maxBuffer: 32 * 1024 * 1024,
    }),
  );
  const graph = new Map(
    metadata.resolve.nodes.map((n) => [
      n.id,
      n.deps.filter((d) => d.dep_kinds.some((k) => k.kind === null || k.kind === "build")).map((d) => d.pkg),
    ]),
  );
  const pkg = (name) => metadata.packages.find((p) => p.name === name).id;
  const reaches = (from, to, seen = new Set()) => {
    if (from === to) return true;
    if (seen.has(from)) return false;
    seen.add(from);
    return (graph.get(from) ?? []).some((n) => reaches(n, to, seen));
  };
  for (const name of ["veg-node", "veg-common", "veg-broker", "veg-publisher"])
    assert.equal(reaches(pkg(name), pkg("veg-vej")), false);
  assert.equal(reaches(pkg("veg-hub"), pkg("veg-broker")), false);
  const vej = metadata.packages.find((p) => p.name === "veg-vej");
  assert.deepEqual(
    vej.dependencies.filter((d) => d.name.startsWith("veg-")).map((d) => d.name),
    ["veg-common"],
  );
  assert.deepEqual(vej.dependencies.find((d) => d.name === "veg-common").features, []);
  function scan(path) {
    for (const e of readdirSync(new URL(path, root), { withFileTypes: true })) {
      const f = `${path}/${e.name}`;
      if (e.isDirectory()) scan(f);
      else if (
        f.endsWith(".rs") &&
        !["crates/veg-hub/src/attention.rs", "crates/veg-hub/src/push.rs"].includes(f)
      )
        assert.doesNotMatch(read(f), /\bveg_vej\b|\bvej\s*(?:::|as\b)/, f);
    }
  }
  scan("crates/veg-hub/src");
  const nodeapi = read("crates/veg-hub/src/nodeapi.rs");
  assert.doesNotMatch(nodeapi.replace("push.observe_operation(&op);", ""), forbidden);
  assert.equal((nodeapi.match(/observe_operation/g) ?? []).length, 1);
  assert.match(nodeapi, /push\.observe_operation\(&op\);\s*let _ = push\.notify\(event\);/);
});
