// Link gate over the git index: Markdown sources are read from the index (staged content), and every
// relative target must be a tracked file or a directory containing one. The result therefore equals
// what a clean checkout of the staged tree would see; untracked files neither satisfy nor break it.
import { execFileSync } from "node:child_process";
import { dirname, join, normalize } from "node:path";
import { localTargets } from "./lib/md-links.mjs";

const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
const tracked = git("ls-files", "--cached").split("\n").filter(Boolean);
const present = new Set(tracked);
for (const file of tracked) {
  for (let dir = dirname(file); dir !== "."; dir = dirname(dir)) present.add(dir);
}

const sources = tracked.filter((f) => f.endsWith(".md"));
let broken = 0;
for (const file of sources) {
  for (const target of localTargets(git("show", `:${file}`))) {
    const path = normalize(join(dirname(file), target)).replace(/\/$/, "");
    if (!present.has(path)) {
      broken++;
      console.error(`${file}: broken link -> ${target}`);
    }
  }
}
if (broken > 0) process.exit(1);
console.log(`markdown links ok (${sources.length} tracked files)`);
