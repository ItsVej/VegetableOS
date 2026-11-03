import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const read = (path) => readFileSync(join(root, path), "utf8");
const tracked = execFileSync("git", ["ls-files"], { cwd: root, encoding: "utf8" })
  .split("\n")
  .filter(Boolean);

// Docker's .dockerignore rules: last match wins, `**/` spans zero or more
// directories, and a pattern also matches every path below a matched directory.
const rules = read(".dockerignore")
  .split("\n")
  .map((line) => line.trim())
  .filter((line) => line && !line.startsWith("#"))
  .map((line) => {
    const include = line.startsWith("!");
    const pattern = (include ? line.slice(1) : line).replace(/\/+$/, "");
    const source = pattern
      .split(/(\*\*\/|\*\*)/)
      .map((part) =>
        part === "**/"
          ? "(?:.*/)?"
          : part === "**"
            ? ".*"
            : part
                .replace(/[.+^${}()|[\]\\]/g, "\\$&")
                .replace(/\*/g, "[^/]*")
                .replace(/\?/g, "[^/]"),
      )
      .join("");
    return { include, regex: new RegExp(`^${source}(/.*)?$`) };
  });
const included = (path) => {
  let keep = true;
  for (const rule of rules) if (rule.regex.test(path)) keep = rule.include;
  return keep;
};
const assertContext = (source, label) => {
  const path = normalize(source)
    .replace(/^\.\/+/, "")
    .replace(/\/+$/, "");
  if (path === ".") return;
  const files = tracked.filter((file) => file === path || file.startsWith(`${path}/`));
  assert(files.length > 0, `${label}: no tracked files`);
  // A directory source may be partly excluded by design; a file must be included.
  assert(files.includes(path) ? included(path) : files.some(included), `${label}: excluded by .dockerignore`);
};

test("every Containerfile COPY, ADD and bind-mount source is in the build context", () => {
  const text = read("image/Containerfile").replace(/\\\n/g, " ");
  let count = 0;
  for (const line of text.split("\n")) {
    const copy = line.match(/^\s*(?:COPY|ADD)\s+(.*)$/);
    if (copy && !/--from=/.test(copy[1])) {
      const words = copy[1].split(/\s+/).filter((word) => word && !word.startsWith("--"));
      for (const source of words.slice(0, -1).filter((word) => !/^https?:\/\//.test(word))) {
        assertContext(source, source);
        count++;
      }
    }
    for (const mount of line.matchAll(/--mount=(\S+)/g)) {
      const fields = Object.fromEntries(mount[1].split(",").map((field) => field.split("=")));
      if (fields.type === "bind" && !fields.from && fields.source) {
        assertContext(fields.source, `mount ${fields.source}`);
        count++;
      }
    }
  }
  assert(count > 0);
});

// Crates the image compiles, plus their normal (non-dev) workspace dependencies.
const imageCrates = () => {
  const pending = [...read("image/Containerfile").matchAll(/-p (veg-[a-z-]+)/g)].map((m) => m[1]);
  const crates = new Set();
  while (pending.length) {
    const name = pending.pop();
    if (crates.has(name)) continue;
    crates.add(name);
    const manifest = read(`crates/${name}/Cargo.toml`);
    // Normal dependency tables only: [dependencies], [target.*.dependencies] and
    // [dependencies.veg-x]; keys may be `veg-x = …` or dotted `veg-x.workspace = …`.
    for (const [, header, body] of manifest.matchAll(/^\[([^\]\n]+)\]\n([\s\S]*?)(?=^\[|(?![\s\S]))/gm)) {
      const table = header.trim();
      const named = table.match(/^(?:target\.[^\]]+\.)?dependencies\.(veg-[a-z-]+)$/);
      if (named) pending.push(named[1]);
      else if (/^(?:target\.[^\]]+\.)?dependencies$/.test(table))
        for (const [, dependency] of body.matchAll(/^(veg-[a-z-]+)\s*[.=]/gm)) pending.push(dependency);
    }
  }
  return crates;
};

// Sources of every non --from COPY/ADD in image/Containerfile, normalized without trailing "/".
const copySources = () => {
  const text = read("image/Containerfile").replace(/\\\n/g, " ");
  const sources = [];
  for (const line of text.split("\n")) {
    const copy = line.match(/^\s*(?:COPY|ADD)\s+(.*)$/);
    if (!copy || /--from=/.test(copy[1])) continue;
    const words = copy[1].split(/\s+/).filter((word) => word && !word.startsWith("--"));
    for (const source of words.slice(0, -1)) sources.push(normalize(source).replace(/\/+$/, ""));
  }
  return sources;
};

test("production include_str!/include_bytes! sources are in the build context", () => {
  const crates = imageCrates();
  assert(crates.has("veg-node") && crates.has("veg-common"));
  for (const file of tracked) {
    const crate = file.match(/^crates\/([^/]+)\/src\/.*\.rs$/)?.[1];
    if (!crate || !crates.has(crate) || /(^|\/)tests?(\.rs|\/)|_tests?\.rs$/.test(file)) continue;
    // Test modules may embed fixtures that never enter the image.
    const production = read(file).replace(
      /^#\[cfg\(test\)\]\n(?:#\[[^\n]*\n)*(?:mod [^\n]+\{\n[\s\S]*?^\}|[^\n]*\n)/gm,
      "",
    );
    for (const [, path] of production.matchAll(/include_(?:str|bytes)!\(\s*"([^"]+)"\s*\)/g)) {
      const resolved = normalize(join(dirname(file), path));
      assertContext(resolved, `${file}: ${path}`);
      // The .dockerignore allow-list is not enough: a build stage must COPY the file too.
      assert(
        copySources().some((source) => resolved === source || resolved.startsWith(`${source}/`)),
        `${file}: ${path} is not copied into any Containerfile build stage`,
      );
    }
  }
});

test("the matcher follows Docker semantics for the known cases", () => {
  assert(included("recipes/opencode-operator/manifest.json"));
  assert(included("crates/veg-node/assistant-check.py"));
  assert(!included("recipes/opencode-operator/__pycache__/x.pyc"));
  assert(!included("recipes/other/manifest.json"));
  for (const secret of [
    "vegos.toml",
    "apps/ui/vegos.toml",
    "crates/veg-cli/src/x.iso",
    "image/rootfs/.tmp-stage",
  ])
    assert(!included(secret), secret);
});
