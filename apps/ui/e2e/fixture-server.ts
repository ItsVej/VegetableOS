// Serves the built Canopy shell and an invented owner API, with the hub's real security headers.
// Run it alone to browse a scenario: `pnpm browser:serve`, then open /__fixture/use/attention.
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import * as garden from "./garden.ts";

const root = fileURLToPath(new URL("../dist/", import.meta.url));
const hubSource = fileURLToPath(new URL("../../../crates/veg-hub/src/static.rs", import.meta.url));
// Read the policy from the hub's source so the harness can never test a weaker one.
const csp = /pub const CSP: &str = "([^"]+)";/.exec(await readFile(hubSource, "utf8"))?.[1];
if (!csp) throw new Error("The hub's content security policy was not found in static.rs");
const securityHeaders = {
  "content-security-policy": csp,
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "cross-origin-opener-policy": "same-origin",
  "cache-control": "no-store",
};
const types: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
};

type Session = { world: garden.World; unhandled: string[]; held: Set<ServerResponse> };
const sessions = new Map<string, Session>();
async function session(scenario: garden.Scenario): Promise<Session> {
  return { world: await garden.scenarios[scenario](), unhandled: [], held: new Set() };
}
sessions.set("default", await session("normal"));

const isScenario = (value: unknown): value is garden.Scenario =>
  typeof value === "string" && Object.hasOwn(garden.scenarios, value);

function send(res: ServerResponse, status: number, body: unknown, headers: Record<string, string> = {}) {
  const text = typeof body === "string" ? body : JSON.stringify(body);
  res.writeHead(status, {
    ...securityHeaders,
    "content-type": typeof body === "string" ? "text/plain; charset=utf-8" : "application/json",
    ...headers,
  });
  res.end(text);
}
async function body(req: IncomingMessage): Promise<unknown> {
  const chunks: Buffer[] = [];
  for await (const chunk of req) chunks.push(chunk as Buffer);
  const text = Buffer.concat(chunks).toString("utf8");
  return text ? JSON.parse(text) : undefined;
}
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function control(req: IncomingMessage, res: ServerResponse, path: string) {
  const [, , action, key] = path.split("/");
  if (action === "ready") return send(res, 200, { ok: true });
  if (action === "use" && isScenario(key)) {
    // For a person browsing: pick a scenario and land on the app.
    const id = randomUUID();
    sessions.set(id, await session(key));
    return send(res, 303, "", { location: "/", "set-cookie": `canopy_fixture=${id}; Path=/; SameSite=Lax` });
  }
  if (action === "sessions" && req.method === "POST" && !key) {
    const wanted = (await body(req)) as { scenario?: unknown } | undefined;
    if (!isScenario(wanted?.scenario)) return send(res, 400, "unknown scenario");
    const id = randomUUID();
    sessions.set(id, await session(wanted.scenario));
    return send(res, 200, { id });
  }
  const current = key ? sessions.get(key) : undefined;
  if (action === "sessions" && current && req.method === "GET") {
    return send(res, 200, { world: current.world, unhandled: current.unhandled });
  }
  if (action === "sessions" && current && req.method === "POST") {
    // A shallow patch of the world, plus per-machine patches keyed by node id.
    const patch = (await body(req)) as Partial<garden.World> & {
      machine?: Record<string, Partial<garden.Machine>>;
    };
    const { machine, ...rest } = patch;
    Object.assign(current.world, rest);
    for (const [node, change] of Object.entries(machine ?? {})) {
      const target = current.world.machines.find((m) => m.node === node);
      if (target) Object.assign(target, change);
    }
    if (current.world.hub !== "hang") {
      for (const response of current.held) response.destroy();
      current.held.clear();
    }
    return send(res, 200, { ok: true });
  }
  return send(res, 404, "no such fixture control");
}

async function owner(req: IncomingMessage, res: ServerResponse, url: URL, current: Session) {
  const { world } = current;
  const method = req.method ?? "GET";
  const path = url.pathname;
  const json = (value: unknown) => send(res, 200, value);
  const troubled = !world.only || path.includes(world.only);
  if (troubled && world.hub === "hang") {
    // Accept the request and say nothing, as the hung hub did.
    current.held.add(res);
    res.on("close", () => current.held.delete(res));
    return;
  }
  if (troubled && world.hub === "down") return void res.destroy();
  if (troubled && world.hub === "bad-gateway")
    return send(res, 502, "<html><body>Bad gateway</body></html>", { "content-type": "text/html" });

  if (path === "/auth/status") return json(world.auth);
  // Passkey ceremonies need the exact HTTPS origin, so the fixture offers none: tests that need a
  // signed-in owner start signed in, or change `auth` to stand in for the ceremony.
  // A hub nobody has claimed yet is waiting for its setup code.
  if (!world.auth.owner && method === "POST" && path === "/auth/bootstrap") {
    const asked = (await body(req)) as { action?: string };
    if (asked?.action === "status") return json({ attempts_left: 5, expired: false });
  }
  if (!world.auth.signed_in) return send(res, 403, "");

  // The models each kind of account brings to the hub.
  const MODELS: Record<string, string[]> = { codex: ["gpt-5.5-codex"], claude: ["claude-opus-5-5"] };
  const exact: Record<string, () => unknown> = {
    "GET /owner/nodes": () => garden.nodes(world),
    "GET /owner/metrics": () => garden.metricNodes(world),
    "GET /owner/tasks": () => garden.tasks(world),
    "GET /owner/approvals": () => world.approvals,
    "GET /owner/adoption": () => [],
    "GET /owner/adoption/credentials": () => [],
    "GET /owner/models": () => ({
      accounts: world.accounts,
      // A hub offers the models of the accounts it has: a Claude account brings no GPT model.
      models: [...new Set(world.accounts.flatMap((account) => MODELS[account.provider] ?? []))],
      models_available: world.accounts.length > 0,
      routing: { enabled: false, subagents: false, ttl_minutes: 60, rebind_on: "quota" },
    }),
    "GET /owner/updates": () => garden.updates(world),
    "GET /owner/updates/progress": () => ({ rollout: null, pending: false, now: Date.now() / 1000 }),
    "GET /owner/push": () => ({ publicKey: Buffer.alloc(65, 4).toString("base64url"), devices: [] }),
    "GET /owner/instructions": () => garden.instructions(world),
    // The other machines keep the hub's recovery copy; a hub on its own has none yet.
    "GET /owner/recovery": () => {
      const keepers = world.machines.slice(1).map((m) => m.node);
      return {
        saved_at: keepers.length ? Math.floor(Date.now() / 1000) - 600 : null,
        held_by: keepers,
        problem: null,
      };
    },
    "GET /owner/workspace-ssh-key": () => ({
      public_key:
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFixtureFixtureFixtureFixtureFixtureFixtureFi workspaces",
    }),
    "POST /owner/panic": () => {
      for (const m of world.machines) m.frozen = true;
      return world.machines.map((m) => ({ node: m.node, result: { status: "frozen" } }));
    },
  };
  const handler = exact[`${method} ${path}`];
  if (handler) return json(handler());
  if (method === "POST" && path === "/owner/approvals/dismiss") {
    const wanted = (await body(req)) as { id?: string };
    world.approvals = world.approvals.filter(
      (row) => Buffer.from(row.canonical.operation.id).toString("hex") !== wanted?.id,
    );
    return json({ ok: true });
  }
  if (method === "POST" && path === "/owner/passkey") {
    // Safety asks once whether a passkey replacement was left unfinished. Here none was: the hub
    // answers null for "resume" and lists no archives.
    const wanted = (await body(req)) as { action?: string };
    if (wanted?.action === "archives") return json([]);
    if (wanted?.action === "resume") return json(null);
  }

  const match = /^\/owner\/nodes\/([^/]+)(\/.*)?$/.exec(path);
  const machine = match
    ? world.machines.find((m) => m.node === decodeURIComponent(match[1] ?? ""))
    : undefined;
  if (!match || !machine) {
    current.unhandled.push(`${method} ${path}`);
    return send(res, 404, "not found");
  }
  const rest = match[2] ?? "";
  // Metrics come from the hub's own store; everything else needs the machine to answer.
  if (method === "GET" && rest === "/metrics") return json(garden.nodeMetrics(machine));
  if (machine.role !== "hub" && (machine.seenAgo === null || machine.seenAgo >= 120))
    return send(res, 503, "no enrolled transport for node");
  if (method === "GET" && rest === "/start-work") return json(garden.startWork(world, machine));
  if (method === "GET" && rest === "/paused-tasks") return json(machine.paused);
  if (method === "GET" && rest === "/model-login") return json({ state: "idle" });
  if (method === "POST" && rest === "/workspaces") {
    const wanted = (await body(req)) as {
      name: string;
      vcpu: number;
      memory_gib: number;
      size_gib: number;
      whole_machine?: boolean;
      t3_connect?: boolean;
    };
    if (machine.workspaces.some((w) => w.name === wanted.name))
      return send(res, 409, "A workspace with this name already exists on this machine.");
    machine.workspaces.push({
      name: wanted.name,
      state: "Stopped",
      size: `${wanted.size_gib}GiB`,
      cpus: String(wanted.vcpu),
      memory: `${wanted.memory_gib}GiB`,
      template: "ubuntu-26.04",
      created_at: new Date().toISOString(),
      t3_connect: wanted.t3_connect !== false,
      whole_machine: wanted.whole_machine === true,
      delete_blocked_reason: null,
      mcp_delivery: "unchecked",
    });
    return json({ status: "created", workspace: wanted.name, t3_connect: wanted.t3_connect !== false });
  }
  const scoped = /^\/workspaces\/([^/]+)\/(.+)$/.exec(rest);
  const workspace = scoped
    ? machine.workspaces.find((w) => w.name === decodeURIComponent(scoped[1] ?? ""))
    : undefined;
  if (scoped && workspace) {
    const action = scoped[2];
    const key = `${machine.node}/${workspace.name}`;
    if (method === "POST" && action === "start") {
      // The real node holds one lock for the whole start, and the hub holds the request open.
      if (Object.keys(world.starting).some((k) => k.startsWith(`${machine.node}/`)))
        return send(res, 409, "This machine is busy with another workspace operation. Try again shortly.");
      if (workspace.state === "Running") return send(res, 409, "This workspace is already running.");
      const began = Date.now();
      world.starting[key] = Math.floor(began / 1000);
      // The start goes on whether or not the browser is still listening. A test ends it early by
      // clearing `starting`.
      const done = (async () => {
        while (key in world.starting && Date.now() - began < world.startSeconds * 1000) await sleep(50);
        delete world.starting[key];
        if (world.failStarts) return;
        workspace.state = "Running";
        workspace.mcp_delivery = "ready";
      })();
      const proxy =
        world.proxySeconds === undefined ? new Promise<never>(() => {}) : sleep(world.proxySeconds * 1000);
      if ((await Promise.race([done.then(() => "done"), proxy.then(() => "proxy")])) === "proxy")
        return send(res, 524, "<html><body>A timeout occurred</body></html>", {
          "content-type": "text/html",
        });
      if (res.destroyed) return;
      return world.failStarts
        ? send(
            res,
            409,
            "Workspace operation refused. Check this machine and its approved workspace configuration.",
          )
        : json({ status: "ok", workspace: workspace.name });
    }
    if (method === "POST" && action === "stop") {
      workspace.state = "Stopped";
      return json({ status: "ok", workspace: workspace.name });
    }
    if (method === "GET" && action === "network")
      return json({
        policy: { other_workspaces: true, local_network: true, internet: true },
        internal_ipv4: "10.44.0.12",
      });
    if (method === "GET" && action === "snapshots")
      return json({
        scope: "workspace",
        snapshots: [
          {
            name: "clean-20261220",
            kind: "clean",
            created: Math.floor(Date.now() / 1000) - 2 * 86400,
            expires: Math.floor(Date.now() / 1000) + 12 * 86400,
          },
        ],
      });
    // A machine reads the skills of a running workspace, and says "stopped" of any other.
    if (method === "GET" && action === "skills")
      return json({ state: workspace.state === "Running" ? "running" : "stopped", skills: [] });
    if (action === "t3-login") {
      if (method === "POST") world.t3[key] = world.t3[key] === "waiting" ? "connected" : "waiting";
      const state = world.t3[key] ?? "idle";
      return json(
        state === "waiting"
          ? { state, url: "https://example.invalid/t3/device", code: "SEED-PLOT" }
          : { state },
      );
    }
  }
  current.unhandled.push(`${method} ${path}`);
  return send(res, 404, "not found");
}

async function asset(res: ServerResponse, path: string) {
  const relative = normalize(path).replace(/^\/+/, "");
  const wanted = relative && extname(relative) ? relative : "index.html";
  try {
    const file = await readFile(join(root, wanted));
    res.writeHead(200, {
      ...securityHeaders,
      "content-type": types[extname(wanted)] ?? "application/octet-stream",
    });
    res.end(file);
  } catch {
    send(res, 404, "not found");
  }
}

const server = createServer((req, res) => {
  const url = new URL(req.url ?? "/", "http://localhost");
  const cookie = /(?:^|;\s*)canopy_fixture=([^;]+)/.exec(req.headers.cookie ?? "")?.[1];
  const current = sessions.get(cookie ?? "default") ?? (sessions.get("default") as Session);
  const run = url.pathname.startsWith("/__fixture/")
    ? control(req, res, url.pathname)
    : url.pathname.startsWith("/owner/") || url.pathname.startsWith("/auth/")
      ? owner(req, res, url, current)
      : asset(res, url.pathname);
  run.catch((error) => {
    console.error(error);
    if (!res.headersSent) send(res, 500, "fixture error");
  });
});
const port = Number(process.env.CANOPY_FIXTURE_PORT ?? 4173);
server.listen(port, "127.0.0.1", () => console.log(`Canopy fixture garden on http://localhost:${port}`));
