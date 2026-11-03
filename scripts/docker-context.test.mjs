import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";

// Docker's .dockerignore rules: last match wins, and a pattern also matches
// every path below a matched directory.
const rules = readFileSync(".dockerignore", "utf8")
  .split("\n")
  .map((line) => line.trim())
  .filter((line) => line && !line.startsWith("#"))
  .map((line) => {
    const include = line.startsWith("!");
    const pattern = (include ? line.slice(1) : line).replace(/\/+$/, "");
    const source = pattern
      .split("**")
      .map((part) =>
        part
          .replace(/[.+^${}()|[\]\\]/g, "\\$&")
          .replace(/\*/g, "[^/]*")
          .replace(/\?/g, "[^/]"),
      )
      .join(".*");
    return { include, regex: new RegExp(`^${source}(/.*)?$`) };
  });
const included = (path) => {
  let keep = true;
  for (const rule of rules) if (rule.regex.test(path)) keep = rule.include;
  return keep;
};

test("every Containerfile COPY source has a tracked file in the build context", () => {
  const tracked = execFileSync("git", ["ls-files"], { encoding: "utf8" }).split("\n").filter(Boolean);
  const text = readFileSync("image/Containerfile", "utf8").replace(/\\\n/g, " ");
  const sources = [];
  for (const line of text.split("\n")) {
    const match = line.match(/^\s*COPY\s+(.*)$/);
    if (!match || /--from=/.test(match[1])) continue;
    const words = match[1].split(/\s+/).filter((word) => word && !word.startsWith("--"));
    sources.push(...words.slice(0, -1));
  }
  assert(sources.length > 0);
  for (const source of sources) {
    const path = source.replace(/^\.\/+/, "").replace(/\/+$/, "");
    if (path === ".") continue;
    if (path === "") continue;
    const files = tracked.filter((file) => file === path || file.startsWith(`${path}/`));
    assert(files.length > 0, `${source}: no tracked files`);
    assert(files.some(included), `${source}: excluded by .dockerignore`);
  }
});

test("the matcher reproduces the operator recipe regression", () => {
  assert(included("recipes/opencode-operator/manifest.json"));
  assert(!included("recipes/opencode-operator/__pycache__/x.pyc"));
  assert(!included("recipes/other/manifest.json"));
  for (const secret of ["apps/ui/vegos.toml", "crates/veg-cli/src/x.iso", "image/rootfs/.tmp-stage"])
    assert(!included(secret), secret);
});
