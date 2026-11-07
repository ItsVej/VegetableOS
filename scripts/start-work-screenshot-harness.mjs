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
  expires: now + 294,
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
let fixtureState = "default";
const server = createServer(async (req, res) => {
  const path = new URL(req.url, "http://localhost").pathname;
  if (path === "/fixture/workspaces") {
    fixtureState = "workspaces";
    res.end("ok");
    return;
  }
  if (path === "/fixture/all-set") {
    fixtureState = "all-set";
    res.end("ok");
    return;
  }
  if (path === "/fixture/signed-in" || path === "/fixture/approval-pending") {
    fixtureState = path.endsWith("approval-pending") ? "approval-pending" : "signed-in";
    res.end("ok");
    return;
  }
  if (
    [
      "/fixture/reserved",
      "/fixture/capacity-error",
      "/fixture/no-capacity",
      "/fixture/refresh-error",
    ].includes(path)
  ) {
    fixtureState = path.split("/").at(-1);
    res.end("ok");
    return;
  }
  if (fixtureState === "capacity-error" && req.method === "POST" && path.endsWith("/workspaces")) {
    res.writeHead(409, { "Content-Type": "text/plain" });
    res.end(
      "Not enough storage headroom. Lower the disk limit or free storage, refresh availability and try again.",
    );
    return;
  }
  if (path === "/fixture/default") {
    fixtureState = "default";
    res.end("ok");
    return;
  }
  if (fixtureState === "refresh-error" && path.endsWith("/start-work")) {
    res.writeHead(503);
    res.end("unavailable");
    return;
  }
  if (path.startsWith("/owner/") || path.startsWith("/auth/")) {
    let data = [];
    if (path === "/auth/status") data = { owner: true, signed_in: true };
    else if (path.endsWith("/model-login"))
      data = {
        state: "waiting",
        url: "https://auth.openai.com/codex/device",
        code: "DEMO-1234",
        expires_in: 180,
        expires_at: Math.floor(Date.now() / 1000) + 180,
      };
    else if (path.endsWith("/start-work"))
      data = {
        template: "ubuntu-26.04-v1",
        defaults: { size_gib: 64, vcpu: 4, memory_gib: 8 },
        capacity: { size_gib: 180, vcpu: 6, memory_gib: 27 },
        whole_machine_available: true,
        resource_availability: {
          size_gib: 180,
          vcpu: 6,
          memory_gib: 27,
          host_vcpu: 2,
          host_memory_gib: 5,
          total_vcpu: 8,
          total_memory_gib: 32,
        },
        workspaces: [],
        templates: { coding: { workspace: "project" } },
        chatgpt: {
          state: "not started",
          reason: "Sign in to connect ChatGPT, then approve it with your passkey so agents can use it.",
        },
        github: {
          state: "unavailable",
          reason: "Needs a one-time setup on the machine. See how.",
        },
        t3: {
          state: "not started",
          reason: "Create a workspace, then use the hub jump host in T3 SSH mode.",
        },
      };
    else if (path === "/owner/nodes") data = nodes;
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
    if (
      (fixtureState === "signed-in" || fixtureState === "approval-pending") &&
      path.endsWith("/start-work")
    ) {
      data.chatgpt = { state: "in progress", reason: "Signed in. Turn it on with your passkey." };
    }
    if (fixtureState === "approval-pending" && path === "/owner/approvals") {
      data = [
        {
          node: "node-carrot",
          canonical: {
            operation: { ...operation, kind: "model-route", node: "node-carrot", target: "node" },
            digest,
          },
        },
      ];
    }
    if (fixtureState === "all-set" && path.endsWith("/start-work")) {
      data.chatgpt = { state: "done", reason: "" };
      data.github = { state: "unavailable", reason: "" };
      data.t3 = { state: "in progress", reason: "" };
      data.whole_machine_available = false;
      data.workspaces = [{ name: "project", state: "Running" }];
    }
    if (fixtureState === "workspaces" && path.endsWith("/start-work")) {
      data.whole_machine_available = false;
      data.workspaces = [
        {
          name: "test",
          state: "Stopped",
          size: "64GiB",
          cpus: "4",
          memory: "8GiB",
          template: "ubuntu-26.04-v1",
          created_at: "2026-11-03T10:00:00Z",
        },
        {
          name: "partial",
          state: "Stopped",
          size: null,
          cpus: "2",
          memory: "2GiB",
          template: null,
          created_at: "2026-11-03T10:01:00Z",
        },
      ];
      data.templates = { coding: { workspace: "test" } };
    }
    if (fixtureState === "reserved" && path.endsWith("/start-work")) {
      data.whole_machine = "project";
      data.whole_machine_available = false;
      data.workspaces = [{ name: "project", state: "Stopped" }];
    }
    if (fixtureState === "no-capacity" && path.endsWith("/start-work")) {
      data.availability_error =
        "Workspace storage availability could not be measured. Check the storage pool in machine settings and refresh availability.";
      data.resource_availability = null;
      data.whole_machine_available = false;
      data.defaults = data.capacity = { size_gib: 0, vcpu: 0, memory_gib: 0 };
    }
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
server.listen(4189, process.env.START_WORK_HOST ?? "127.0.0.1", () =>
  process.stdout.write("Mock Canopy: http://localhost:4189\n"),
);
