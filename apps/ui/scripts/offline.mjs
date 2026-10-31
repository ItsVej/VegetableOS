import { createHash } from "node:crypto";
import fs from "node:fs/promises";

const root = new URL("../dist/", import.meta.url);
const html = await fs.readFile(new URL("index.html", root));
const version = createHash("sha256").update(html).digest("hex").slice(0, 16);
const assets = (await fs.readdir(new URL("assets/", root))).map((name) => `/assets/${name}`);
const worker = new URL("sw.js", root);
await fs.writeFile(
  worker,
  (await fs.readFile(worker, "utf8"))
    .replace("ui-shell-v1", `ui-shell-${version}`)
    .replace("const ASSETS = [];", `const ASSETS = ${JSON.stringify(assets)};`),
);
