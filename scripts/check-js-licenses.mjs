// Fails if any production or dev JS dependency uses a licence outside the Apache-2.0-compatible allow-list.
import { execFileSync } from "node:child_process";

const allowed = new Set([
  "Apache-2.0",
  "MIT",
  "MIT-0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "0BSD",
  "Unicode-3.0",
  "Zlib",
  "CC0-1.0",
  "CC-BY-4.0",
  "BlueOak-1.0.0",
  "Python-2.0",
  "Unlicense",
  // File-level copyleft; fine to depend on unmodified (e.g. lightningcss via Tailwind at build time).
  "MPL-2.0",
]);

const isAllowed = (expr) =>
  expr
    .replace(/[()]/g, "")
    .split(/\s+OR\s+/)
    .some((alt) => alt.split(/\s+AND\s+/).every((id) => allowed.has(id.trim())));

const report = JSON.parse(
  execFileSync("pnpm", ["licenses", "list", "--recursive", "--json"], { encoding: "utf8" }),
);
const bad = Object.entries(report).filter(([license]) => !isAllowed(license));

if (bad.length > 0) {
  for (const [license, pkgs] of bad) {
    console.error(`disallowed licence ${license}: ${pkgs.map((p) => p.name).join(", ")}`);
  }
  process.exit(1);
}
console.log(`js licences ok (${Object.keys(report).length} licence kinds)`);
