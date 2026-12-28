// Serves the built Canopy shell and an invented owner API, with the hub's real security headers.
// Run it alone to browse a scenario: `pnpm browser:serve`, then open /__fixture/use/attention.
import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { extname, join, normalize } from "node:path";
import type { Duplex } from "node:stream";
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

type Session = {
  world: garden.World;
  unhandled: string[];
  held: Set<ServerResponse>;
  /** What the owner did on each desktop connection, in order. */
  desktops: unknown[][];
};
const sessions = new Map<string, Session>();
async function session(scenario: garden.Scenario): Promise<Session> {
  return { world: await garden.scenarios[scenario](), unhandled: [], held: new Set(), desktops: [] };
}
sessions.set("default", await session("normal"));

/**
 * How the hub reaches a machine other than itself. The machine visits the hub every two seconds;
 * each visit brings back the answer to the one command it took last time and takes the next,
 * oldest first. So one question takes two visits, and every question asked meanwhile waits its turn.
 */
type Relay = { waiting: (() => void)[]; visiting: boolean };
const relays = new WeakMap<garden.Machine, Relay>();
function relayed(world: garden.World, machine: garden.Machine): Promise<void> {
  if (machine.role === "hub") return Promise.resolve();
  const relay = relays.get(machine) ?? { waiting: [], visiting: false };
  relays.set(machine, relay);
  return new Promise((answered) => {
    relay.waiting.push(answered);
    if (relay.visiting) return;
    relay.visiting = true;
    void (async () => {
      let carried: (() => void) | undefined;
      do {
        await sleep(world.relayMs);
        carried?.();
        carried = relay.waiting.shift();
      } while (carried);
      relay.visiting = false;
    })();
  });
}

/** Machines that are making a workspace right now. */
const making = new WeakSet<garden.Machine>();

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
/** What a shell prints when it opens, and one command an owner might have typed. */
const shellGreeting = (workspace: string) =>
  [
    "Welcome to Ubuntu 26.04 LTS",
    "",
    `veg@${workspace}:~$ git -C project status --short --branch`,
    "## main...origin/main",
    " M README.md",
    `veg@${workspace}:~$ `,
  ].join("\r\n");

/**
 * The guest console behind the desktop page. FIXTURE_CONSOLE names a command that speaks the
 * console helper's protocol, to use a real machine; without it there is a drawn screen.
 */
function desktopSocket(req: IncomingMessage, socket: Duplex) {
  const accept = createHash("sha1")
    .update(`${req.headers["sec-websocket-key"]}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
    .digest("base64");
  socket.write(
    `HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`,
  );
  const send = (message: Buffer) => {
    // A browser refuses a length that would have fitted a shorter form.
    const size = message.length;
    const head = Buffer.alloc(size < 126 ? 2 : size < 65536 ? 4 : 10);
    head[0] = 0x82;
    head[1] = size < 126 ? size : size < 65536 ? 126 : 127;
    if (head.length === 4) head.writeUInt16BE(size, 2);
    if (head.length === 10) head.writeBigUInt64BE(BigInt(size), 2);
    if (socket.writable) socket.write(Buffer.concat([head, message]));
  };
  const state = (value: object) =>
    send(Buffer.concat([Buffer.from([1]), Buffer.from(JSON.stringify(value))]));
  const command = process.env["FIXTURE_CONSOLE"]?.split(" ");
  const helper = command && spawn(command[0] ?? "", command.slice(1), { stdio: ["pipe", "pipe", "inherit"] });
  const received: unknown[] = [];
  sessionOf(req).desktops.push(received);
  let waiting = Buffer.alloc(0);
  helper?.stdout.on("data", (data: Buffer) => {
    waiting = Buffer.concat([waiting, data]);
    while (waiting.length >= 4 && waiting.length >= 4 + waiting.readUInt32BE(0)) {
      const end = 4 + waiting.readUInt32BE(0);
      send(waiting.subarray(4, end));
      waiting = waiting.subarray(end);
    }
  });
  helper?.on("exit", () => socket.end());
  if (!helper) {
    state({ absolute: true, clipboard: true });
    send(desktopFrame);
  }
  let incoming = Buffer.alloc(0);
  socket.on("error", () => socket.destroy());
  socket.on("close", () => helper?.stdin.end());
  socket.on("data", (data: Buffer) => {
    incoming = Buffer.concat([incoming, data]);
    for (;;) {
      if (incoming.length < 6) return;
      let length = (incoming[1] ?? 0) & 127;
      let at = 2;
      if (length === 126) [length, at] = [incoming.readUInt16BE(2), 4];
      else if (length === 127) [length, at] = [Number(incoming.readBigUInt64BE(2)), 10];
      if (incoming.length < at + 4 + length) return;
      const mask = incoming.subarray(at, at + 4);
      const text = Buffer.from(incoming.subarray(at + 4, at + 4 + length));
      for (let i = 0; i < length; i++) text[i] = (text[i] ?? 0) ^ (mask[i % 4] ?? 0);
      const kind = (incoming[0] ?? 0) & 15;
      incoming = incoming.subarray(at + 4 + length);
      if (kind === 8) return socket.end(Buffer.from([0x88, 0]));
      if (kind !== 1) continue;
      const event = JSON.parse(text.toString());
      received.push(event);
      helper?.stdin.write(`${text}\n`);
      // The drawn guest answers every C with a copy.
      if (helper || event.t !== "key" || event.code !== 0x2e || !event.down) continue;
      state({ copied: true });
      send(Buffer.concat([Buffer.from([3]), Buffer.from("copied in the guest")]));
    }
  });
}

/** A desktop to look at: a 1280 × 720 WebP with a panel along the top, made for this page. */
const desktopFrame = (() => {
  const image = Buffer.from(
    "UklGRt4BAABXRUJQVlA4TNEBAAAv/8SzAM9BEAhyPlPsb7YAQbYt7mB+gmzbUGdzhM9/EfrdToEEXA6AGMm2aevp27ZtK//QVtUPYXVE/3PAf/7zn//85z//+c9//v8z5D//+c9//mfEf/7zn//8z5j//C8AE/7zvwBM8Z///Oc//zPNf/7zn//8zwz/+V8AZvnP/wIwx3/+85///M88//nPf/7zPwv8538BWOQ//wvAEv/5z3/+8z/L/Oc///nP/6zwn/8FYJX//C8Aa/znP//5z/+s85///Oc//7PBf/4XgE3+878AbPGf//znP/+zzX/+85///M8O//lfAHb5z/8CsMd//vOf//zPPv/5z3/+8z8H/Od/ATjkP/8LwBH/+c9//vM/x/znP//5z/+c8J//BeCU//wvAGf85z//+c//nPOf//znP/9zwX/+F4BL/vO/AFzxn//85z//c81//vOf//zPDf/5XwBu+c//AnDHf/7zn//8zz3/+c9//vM/D/znfwF45D//C8AT//nPf/7zP8/85z//+c//vPCf/wXglf/8LwBv/Oc///nP/7zzn//85z//88F//heAT/7zvwB88Z///Oc///PNf/7zn//8zw//+V8AfvnP/wLwx3/+85///A8A",
    "base64",
  );
  const head = Buffer.alloc(17);
  head[0] = 2;
  head.writeUInt32BE(1, 1);
  head.writeUInt16BE(1280, 5);
  head.writeUInt16BE(720, 7);
  head.writeUInt32BE(image.length, 13);
  return Buffer.concat([head, image]);
})();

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
    return send(res, 200, {
      world: current.world,
      unhandled: current.unhandled,
      desktops: current.desktops,
    });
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
  // Accept the request and say nothing.
  const hold = () => {
    current.held.add(res);
    res.on("close", () => current.held.delete(res));
  };
  if (troubled && world.hub === "hang") return hold();
  if (troubled && world.hub === "down") return void res.destroy();
  // The access service's session ended: it sends every request to its own sign-in page.
  if (troubled && world.hub === "sign-in-expired")
    return send(res, 302, "", { location: "https://access.invalid/login" });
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
    "GET /owner/adoption": () => garden.adoption(world),
    "GET /owner/adoption/credentials": () => [],
    "GET /owner/models": () => ({
      accounts: world.accounts,
      // A hub offers the models of the accounts it has: a Claude account brings no GPT model.
      models: [...new Set(world.accounts.flatMap((account) => MODELS[account.provider] ?? []))],
      models_available: world.accounts.length > 0,
      providers: [...new Set(world.accounts.map((account) => account.provider))],
      // A new hub keeps one account per workspace until its quota runs out, subagents included.
      routing: { enabled: true, subagents: true, ttl_minutes: 60, rebind_on: "quota" },
    }),
    "GET /owner/updates/progress": () => ({
      rollout: garden.rollout(world),
      pending: false,
      now: Math.floor(Date.now() / 1000),
    }),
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
  };
  // Frost reaches the machines that answer. When one does not, the hub says 503 and still lists
  // what each machine said, as text.
  if (method === "POST" && path === "/owner/panic") {
    const rows = world.machines.map((m) => {
      if (garden.offline(m) || m.silent) return { node: m.node, error: "node is offline" };
      garden.frost(m);
      return { node: m.node, result: { status: "frozen", egress: "dropped", tokens: "revoked" } };
    });
    return rows.some((row) => "error" in row) ? send(res, 503, JSON.stringify(rows)) : json(rows);
  }
  // The update list asks every machine at once and answers when the last one has. A machine that
  // went quiet a moment ago holds it up; one the hub already calls offline is an error row at once.
  if (method === "GET" && path === "/owner/updates") {
    if (world.machines.some((m) => m.silent && !garden.offline(m))) return hold();
    await Promise.all(world.machines.filter((m) => !garden.offline(m)).map((m) => relayed(world, m)));
    return json(garden.updates(world));
  }
  const handler = exact[`${method} ${path}`];
  if (handler) return json(handler());
  if (method === "POST" && path === "/owner/approvals/dismiss") {
    const wanted = (await body(req)) as { id?: string };
    world.approvals = world.approvals.filter(
      (row) => Buffer.from(row.canonical.operation.id).toString("hex") !== wanted?.id,
    );
    return json({ ok: true });
  }
  if (method === "POST" && path === "/owner/adoption/prepare") {
    const answer = garden.prepareJoin(
      world,
      ((await body(req)) as { machines?: Record<string, string> })?.machines,
    );
    return typeof answer === "number" ? send(res, answer, "") : json(answer);
  }
  // The fixture has no passkey to check an approval with, so it refuses one as the hub refuses a bad one.
  if (method === "POST" && path === "/owner/adoption/deliver") return send(res, 400, "");
  if (method === "POST" && path === "/owner/adoption/forget") {
    const wanted = (await body(req)) as { fingerprint?: string };
    const row = world.joining.find((m) => m.fingerprint === wanted?.fingerprint);
    if (!row) return send(res, 404, "");
    if (!["Discovered", "Awaiting approval"].includes(row.state)) return send(res, 409, "");
    world.joining = world.joining.filter((m) => m !== row);
    return json({ forgotten: true });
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
    return send(res, 503, "node is offline");
  if (machine.silent) return hold();
  // The hub talks to itself directly. Every other machine fetches its work and brings the answer.
  await relayed(world, machine);
  // A machine makes one change at a time, and a start can take minutes. Meanwhile it answers only
  // what it can read without waiting for that change; everything else waits its turn. The hub's
  // own machine gives up after twenty seconds, the others answer when the start has ended.
  // A machine on an older release reads nothing alongside: it does one thing at a time, and only
  // a sign-in code is answered from the visit itself.
  const waits = !(world.oldRelease && machine.role !== "hub"
    ? rest === "/model-login" || /^\/workspaces\/[^/]+\/t3-login$/.test(rest)
    : ["/start-work", "/paused-tasks", "/model-login"].includes(rest) ||
      /^\/workspaces\/[^/]+\/(?:network|skills|t3-login)$/.test(rest));
  const busy = () =>
    making.has(machine) || Object.keys(world.starting).some((k) => k.startsWith(`${machine.node}/`));
  if (method === "GET" && waits && busy()) {
    const asked = Date.now();
    while (busy() && !res.destroyed) {
      if (machine.role === "hub" && Date.now() - asked > 20_000)
        return send(res, 409, "node refused operation");
      await sleep(50);
    }
    if (res.destroyed) return;
  }
  if (method === "GET" && rest === "/start-work") return json(garden.startWork(world, machine));
  // Paused work is the model broker's to report, and a hub that has no account yet runs none:
  // the hub's own machine then answers with the error of the file it could not open.
  if (method === "GET" && rest === "/paused-tasks" && machine.role === "hub" && !world.accounts.length)
    return send(res, 409, "No such file or directory (os error 2)");
  if (method === "GET" && rest === "/paused-tasks") return json(machine.paused);
  if (method === "GET" && rest === "/model-login") return json({ state: "idle" });
  // Turning models on is prepared here and approved with the owner's passkey.
  if (method === "POST" && rest === "/model-route" && machine.role === "hub")
    return json(await garden.modelRoute(world));
  // The desktop opens a session here and then holds a WebSocket.
  const desktop = /^\/workspaces\/([^/]+)\/desktop$/.exec(rest);
  if (method === "POST" && desktop) return json({ session: "ab".repeat(24) });
  // A terminal inside a workspace: the page opens a session and then polls it.
  const inside = /^\/workspaces\/([^/]+)\/shell$/.exec(rest);
  if (method === "POST" && inside) {
    const asked = (await body(req)) as { action: string };
    const workspace = machine.workspaces.find((w) => w.name === decodeURIComponent(inside[1] ?? ""));
    if (!workspace) return send(res, 404, "not found");
    if (asked.action === "close" || workspace.state !== "Running") return json({ state: "closed" });
    const first = asked.action === "open";
    return json({
      session: "fixture-shell",
      state: "open",
      ...(first ? { output: Buffer.from(shellGreeting(workspace.name)).toString("hex") } : {}),
    });
  }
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
      return send(res, 409, `Workspace '${wanted.name}' already exists. Find it under Workspaces.`);
    // The machine goes on making it whether or not the browser is still listening.
    making.add(machine);
    const asked = Date.now();
    while (Date.now() - asked < (world.createSeconds ?? 0) * 1000) await sleep(50);
    making.delete(machine);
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
      // The machine boots the workspace first and prepares it afterwards: it is listed as Running
      // for most of the start. A start that fails here fails before the boot.
      const booted = Math.min(world.startSeconds * 300, 1000);
      const done = (async () => {
        while (key in world.starting && Date.now() - began < world.startSeconds * 1000) {
          if (!world.failStarts && Date.now() - began >= booted) workspace.state = "Running";
          await sleep(50);
        }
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
            "This machine reported a problem with the operation. Check the workspace's state before trying again.",
          )
        : json({ status: "ok", workspace: workspace.name });
    }
    if (method === "POST" && action === "stop") {
      if (machine.hung === workspace.name && !/[?&]force=true(&|$)/.test(req.url ?? ""))
        return send(
          res,
          409,
          "This workspace did not shut down in time and is still running. Try again, or open it and choose Turn off now under More actions.",
        );
      if (machine.hung === workspace.name) {
        delete machine.hung;
        machine.alerts = machine.alerts.filter((rule) => rule !== "stuck_vm");
      }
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

function sessionOf(req: IncomingMessage) {
  const cookie = /(?:^|;\s*)canopy_fixture=([^;]+)/.exec(req.headers.cookie ?? "")?.[1];
  return sessions.get(cookie ?? "default") ?? (sessions.get("default") as Session);
}
const server = createServer((req, res) => {
  const url = new URL(req.url ?? "/", "http://localhost");
  const current = sessionOf(req);
  const run = url.pathname.startsWith("/__fixture/")
    ? control(req, res, url.pathname)
    : url.pathname.startsWith("/owner/") || url.pathname.startsWith("/auth/")
      ? owner(req, res, url, current)
      : // A proxy in front of a hub that is off answers for the page as well.
        current.world.hub === "bad-gateway" && req.headers["sec-fetch-mode"] === "navigate"
        ? Promise.resolve(
            send(res, 502, "<html><body>Bad gateway</body></html>", { "content-type": "text/html" }),
          )
        : asset(res, url.pathname);
  run.catch((error) => {
    console.error(error);
    if (!res.headersSent) send(res, 500, "fixture error");
  });
});
server.on("upgrade", (req, socket) => {
  if (/^\/owner\/nodes\/[^/]+\/workspaces\/[^/]+\/desktop\?session=/.test(req.url ?? ""))
    desktopSocket(req, socket);
  else socket.destroy();
});
const port = Number(process.env.CANOPY_FIXTURE_PORT ?? 4173);
server.listen(port, "127.0.0.1", () => console.log(`Canopy fixture garden on http://localhost:${port}`));
