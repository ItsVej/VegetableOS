import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

// Rules for elements that no longer exist are how the stylesheet grew to several redesigns deep.
// A class the stylesheet names must be written somewhere in the app.
it("styles nothing that the app does not render", () => {
  const files: string[] = ["index.html"];
  (function walk(directory: string) {
    for (const name of readdirSync(directory)) {
      const path = join(directory, name);
      if (statSync(path).isDirectory()) walk(path);
      else if (/\.tsx?$/.test(name) && !/\.(test|gen)\./.test(name)) files.push(path);
    }
  })("src");
  const words = new Set(
    files
      .map((file) => readFileSync(file, "utf8"))
      .join("\n")
      .match(/[A-Za-z_][\w-]*/g),
  );
  // Written at run time: machine states (`state-${…}` in nodes.tsx) and the terminal's own markup.
  const known = (name: string) => words.has(name) || /^(state-|xterm)/.test(name);

  const css = readFileSync("src/index.css", "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  const selectors = [...css.matchAll(/(?:^|[{};])\s*([^{};@]+)\{/g)].map((match) => match[1] ?? "");
  const unknown = new Set<string>();
  for (const selector of selectors)
    for (const [, name] of selector.matchAll(/\.(-?[A-Za-z_][\w-]*)/g))
      if (name && !known(name)) unknown.add(name);
  expect([...unknown].sort()).toEqual([]);
});
