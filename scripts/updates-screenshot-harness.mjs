// Local, credential-free screenshot fixture. Run after pnpm --filter ui build.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join } from "node:path";
import { createHash } from "node:crypto";
const root = new URL("../apps/ui/dist/", import.meta.url).pathname;
const now = Math.floor(Date.now() / 1000);
const nodes = [
  { node: "node-carrot", name: "Carrot", state: "Ready", model: "Dell XPS 15 · 32 GB", role: "hub" },
  { node: "node-corn", name: "Corn", state: "Ready", model: "HP ProBook · 16 GB" },
];
const operation = {
  kind: "os-update",
  node: "batch",
  target: "fleet",
  parameters: {
    nodes: JSON.stringify(nodes.map((n) => n.node)),
    version: "v0.9.0",
    image_digest: `sha256:${"a".repeat(64)}`,
    manifest_digest: "b".repeat(64),
  },
  id: Array(32).fill(1),
  expires: now + 3600,
};
const u64 = (n) => {
  const b = Buffer.alloc(8);
  b.writeBigUInt64BE(BigInt(n));
  return b;
};
const field = (s) => {
  const b = Buffer.from(s);
  return Buffer.concat([u64(b.length), b]);
};
const parameters = Object.entries(operation.parameters).sort(([a], [b]) => a.localeCompare(b));
const digest = createHash("sha256")
  .update(
    Buffer.concat([
      Buffer.from("VegetableOS/owner-approval/v1\0"),
      ...[operation.kind, operation.node, operation.target].map(field),
      u64(parameters.length),
      ...parameters.flatMap(([k, v]) => [field(k), field(v)]),
      Buffer.from(operation.id),
      u64(operation.expires),
    ]),
  )
  .digest("hex");
const server = createServer(async (req, res) => {
  const path = new URL(req.url, "http://localhost").pathname;
  if (path.startsWith("/owner/")) {
    let data = [];
    if (path === "/owner/nodes") data = nodes;
    else if (path === "/owner/updates")
      data = nodes.map((n) => ({
        ...n,
        result: {
          current_version: "v0.8.2",
          current_digest: `sha256:${"c".repeat(64)}`,
          available: true,
          checked_at: now,
          target: { version: "v0.9.0", image_digest: operation.parameters.image_digest },
          progress: { state: "available" },
        },
      }));
    else if (path === "/owner/approvals") data = [{ node: "batch", canonical: { operation, digest } }];
    else if (path === "/owner/metrics") data = nodes.map((n) => ({ node: n.node, last_seen: now }));
    else if (path.endsWith("/metrics"))
      data = {
        points: [{ observed_at: now, metrics: { cpu_percent: 12, memory_percent: 30 } }],
        workspaces: [],
        alerts: [],
      };
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify(data));
    return;
  }
  try {
    const file = path.includes(".") ? path : "/index.html";
    const data = await readFile(join(root, file));
    res.writeHead(200, {
      "Content-Type":
        {
          ".html": "text/html",
          ".js": "application/javascript",
          ".css": "text/css",
          ".svg": "image/svg+xml",
          ".webmanifest": "application/manifest+json",
        }[extname(file)] ?? "application/octet-stream",
    });
    res.end(data);
  } catch {
    res.writeHead(404);
    res.end();
  }
});
server.listen(4187, "127.0.0.1", () => process.stdout.write("Mock Canopy: http://localhost:4187\n"));
