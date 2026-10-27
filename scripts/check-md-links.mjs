// Verifies that relative links in Markdown files (tracked and untracked, honouring .gitignore) point at
// existing files or directories.
// Checked forms: inline `[x](path)`, `[x](path "title")`, `[x](<path with spaces>)`, and reference
// definitions `[x]: path`. Fenced code blocks are skipped.
// Known limits: paths containing `)` and HTML `<a href>` links are not checked.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";

const files = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "*.md"], {
  encoding: "utf8",
})
  .split("\n")
  .filter(Boolean);

const inline = /\]\(\s*(<[^>]+>|[^)\s]+)(?:\s+"[^"]*")?\s*\)/g;
const reference = /^\s{0,3}\[[^\]]+\]:\s*(<[^>]+>|\S+)/gm;
const external = /^(https?:|mailto:|#|t3-thread:|file:)/;

let broken = 0;
for (const file of files) {
  if (!existsSync(file)) continue; // deleted in the working tree
  const text = readFileSync(file, "utf8").replace(/^(```|~~~)[\s\S]*?^\1/gm, "");
  const targets = [...text.matchAll(inline), ...text.matchAll(reference)].map((m) =>
    (m[1] ?? "").replace(/^<|>$/g, ""),
  );
  for (const target of targets) {
    if (external.test(target) || target.startsWith("/")) continue;
    const path = decodeURIComponent(target.split("#")[0] ?? "");
    if (path && !existsSync(resolve(dirname(file), path))) {
      broken++;
      console.error(`${file}: broken link -> ${target}`);
    }
  }
}
if (broken > 0) process.exit(1);
console.log(`markdown links ok (${files.length} files)`);
