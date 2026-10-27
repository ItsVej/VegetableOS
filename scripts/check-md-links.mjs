// Verifies that every relative link in tracked Markdown files points at an existing file or directory.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";

const files = execFileSync("git", ["ls-files", "*.md"], { encoding: "utf8" }).split("\n").filter(Boolean);
const link = /\]\(([^)\s]+)\)/g;
let broken = 0;
for (const file of files) {
  for (const [, target] of readFileSync(file, "utf8").matchAll(link)) {
    if (/^(https?:|mailto:|#|t3-thread:|file:)/.test(target) || target.startsWith("/")) continue;
    const path = decodeURIComponent(target.split("#")[0] ?? "");
    if (path && !existsSync(resolve(dirname(file), path))) {
      broken++;
      console.error(`${file}: broken link -> ${target}`);
    }
  }
}
if (broken > 0) process.exit(1);
console.log(`markdown links ok (${files.length} files)`);
