import assert from "node:assert/strict";
import { test } from "node:test";
import { localTargets, stripCode } from "./lib/md-links.mjs";

test("inline links with every title form and angle brackets", () => {
  assert.deepEqual(
    localTargets(
      [
        "[a](a.md) [b](b.md \"t\") [c](c.md 't') [d](d.md (t)) [e](<e f.md>) [g](g.md#anchor)",
        "[h](https://x.y) [i](#top) [j](/abs.md)",
      ].join("\n"),
    ),
    ["a.md", "b.md", "c.md", "d.md", "e f.md", "g.md"],
  );
});

test("reference definitions are checked, footnotes are not", () => {
  assert.deepEqual(localTargets("[ref]: docs/x.md\n[^1]: See the plan.\n"), ["docs/x.md"]);
});

test("fenced code at any indentation and inline code spans are skipped", () => {
  const md = [
    "- item",
    "      ```mermaid",
    "      [no](missing.md)",
    "      ```",
    "`[no](span.md)` [yes](y.md)",
  ].join("\n");
  assert.deepEqual(localTargets(md), ["y.md"]);
  assert.equal(stripCode("~~~\n[x](z.md)\n~~~\nok").trim(), "ok");
});
