import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";
const root = new URL("../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");

test("hub approval forwards the unchanged canonical assertion", () => {
  const source = read("crates/veg-hub/src/api/mod.rs");
  const approve = source.slice(
    source.indexOf("async fn approve("),
    source.indexOf("async fn", source.indexOf("async fn approve(") + 1),
  );
  assert.ok(approve.length > 100);
  assert.match(approve, /relay_approval\(s, a\.operation, canonical\)/);
  const relay = source.slice(source.indexOf("async fn relay_approval("), source.indexOf("async fn prepare("));
  assert.match(relay, /vec!\["apply"\.into\(\), canonical\.to_string\(\)\]/);
});

test("the hub never links the broker, and a panic ends the process", () => {
  assert.match(read("Cargo.toml").replace(/#.*$/gm, ""), /^panic\s*=\s*"abort"\s*$/m);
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
  assert.equal(reaches(pkg("veg-hub"), pkg("veg-broker")), false);
});
