// Fails if any JS dependency's SPDX licence expression is not satisfiable with the allow-list
// (see scripts/lib/licenses.mjs). Always runs; never silently skips.
import { execFileSync } from "node:child_process";
import { satisfiable } from "./lib/licenses.mjs";

const report = JSON.parse(
  execFileSync("pnpm", ["licenses", "list", "--recursive", "--json"], { encoding: "utf8" }),
);
let bad = 0;
for (const [license, pkgs] of Object.entries(report)) {
  let ok = false;
  try {
    ok = satisfiable(license);
  } catch (e) {
    console.error(String(e));
  }
  if (!ok) {
    bad++;
    console.error(`disallowed licence ${license}: ${pkgs.map((p) => p.name).join(", ")}`);
  }
}
if (bad > 0) process.exit(1);
if (Object.keys(report).length === 0) {
  console.error("no licences reported by pnpm; failing closed");
  process.exit(1);
}
console.log(`js licences ok (${Object.keys(report).length} licence expressions)`);
