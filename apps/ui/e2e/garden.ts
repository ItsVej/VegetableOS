// An invented garden for the browser harness. Every name, model and address here is made up.
// Responses are typed against the generated owner API so a hub change that the UI has not
// caught up with fails `tsc` here first.
import type { Setup } from "../src/components/start-work.tsx";
import type { UpdateRow } from "../src/components/updates.tsx";
import type { components, paths } from "../src/lib/api.gen.ts";
import { hex, operationDigest } from "../src/lib/approval.ts";

type Ok<P extends keyof paths, M extends "get" | "post"> = paths[P][M] extends {
  responses: { 200: { content: { "application/json": infer T } } };
}
  ? T
  : never;

export type Queue = components["schemas"]["Queue"];
export type NodeRow = Ok<"/owner/nodes", "get">[number] & {
  node: string;
  name: string;
  role: "hub" | "node";
  state: string;
  last_seen?: number;
  member?: boolean;
};
export type NodeMetrics = Ok<"/owner/nodes/{node}/metrics", "get">;
export type StartWork = Ok<"/owner/nodes/{node}/start-work", "get"> & Setup;
type Rule = NodeMetrics["active_alerts"][number]["rule"];

export type Workspace = NonNullable<Setup["workspaces"]>[number];
export type Machine = {
  node: string;
  name: string;
  role: "hub" | "node";
  model: string;
  /** Seconds since this machine last reported to the hub. null: it has never reported. */
  seenAgo: number | null;
  /** Seconds since the last metrics sample, when monitoring lags behind the machine itself. */
  readingsAgo?: number;
  frozen: boolean;
  /**
   * The machine has just stopped answering, but reported less than two minutes ago: the hub still
   * hands it requests and waits, as it does for a machine that lost power a moment ago.
   */
  silent?: boolean;
  /** The workspace here that hangs: it never shuts down when it is asked to. */
  hung?: string;
  /** This workspace died too often, and stays off. */
  off?: string;
  workspaces: Workspace[];
  gauges: {
    cpu_percent: number;
    memory_percent: number;
    pool_data_percent?: number;
    battery_percent?: number;
  };
  alerts: Rule[];
  paused: string[];
  cores: number;
  memoryGib: number;
  diskGib: number;
  /** The PC this machine runs inside, when it was added with `veg machine add` and not installed on a spare one. */
  keptIn?: string;
};
/** A machine that has asked to join and is not in the garden yet. */
export type Joining = {
  fingerprint: string;
  model: string;
  disk_serial: string;
  state: "Discovered" | "Awaiting approval" | "Delivering" | "Delivered";
  /** null: it joined the hub's own channel with a stick. Otherwise it was only seen on the network. */
  address: string | null;
  name: string;
  /** A stick machine that is not connected at this moment cannot be approved: the hub answers 409. */
  away?: boolean;
};
export type World = {
  auth: { owner: boolean; signed_in: boolean };
  /** How the owner API answers: normally, never (a hung hub), not at all, or with a proxy error page. */
  hub: "ok" | "hang" | "down" | "bad-gateway" | "sign-in-expired";
  /** Limit `hub` trouble to paths containing this text; every other path answers normally. */
  only?: string;
  machines: Machine[];
  joining: Joining[];
  approvals: Queue;
  accounts: { provider: string; name: string; health?: string; quota?: string }[];
  /**
   * The owner has turned models on with a passkey. Signing in to a provider does not do that: an
   * account without it is only an account, and the hub's own machine says so.
   */
  modelsOn: boolean;
  /**
   * What the update check finds, or the fleet update the hub is applying or last applied.
   * `unreachable`: no machine could fetch the release list, so every row is that error.
   */
  update: "none" | "available" | "unreachable" | "running" | "failed" | "rolled-back" | "interrupted";
  /**
   * How often a machine other than the hub visits the hub, in milliseconds. A real one comes every
   * 2000: it takes one command per visit and brings the answer on the next, so a question takes
   * about four seconds and each further one asked meanwhile two more. Measured on a real fleet:
   * the update check 3.7 s, the workspace list behind it 5.7 s. The suite keeps the visits short;
   * a test that cares sets the real figure.
   */
  relayMs: number;
  /** Seconds a workspace start takes. The request is held that long, as the real hub holds it. */
  startSeconds: number;
  /**
   * Seconds the machine takes to make a new workspace; the request is held that long. Measured on
   * a real fleet: 117 s on a machine that had not made one before.
   */
  createSeconds?: number;
  /**
   * The fleet runs a release from before the hub listed the starts it waits on: the listing has no
   * `operations`, and while a start runs on a machine, that machine does not answer its listing.
   */
  oldRelease?: boolean;
  /** Starts end with the workspace still stopped, as when the machine refuses or fails. */
  failStarts?: boolean;
  /** A proxy in front of the hub gives up on a held request after this many seconds. */
  proxySeconds?: number;
  /** Starts in flight, by "node/name", with their start time in epoch seconds. */
  starting: Record<string, number>;
  t3: Record<string, "idle" | "waiting" | "connected">;
};

const id = (seed: string) => `node-${seed.repeat(29)}`;
// The hub's own machine is known by its host name, not by a fingerprint.
export const HUB = "carrot-hub";
export const SECOND = id("b2");
export const THIRD = id("c3");

const workspace = (name: string, state: string, extra: Partial<Workspace> = {}): Workspace => ({
  name,
  state,
  size: "64GiB",
  cpus: "4",
  memory: "8GiB",
  template: "ubuntu-26.04",
  created_at: "2026-11-02T09:14:00Z",
  t3_connect: true,
  whole_machine: false,
  delete_blocked_reason: null,
  mcp_delivery: state === "Running" ? "ready" : "unchecked",
  ...extra,
});
const machine = (node: string, name: string, extra: Partial<Machine> = {}): Machine => ({
  node,
  name,
  role: "node",
  model: "Yarrow Tower T40",
  seenAgo: 12,
  frozen: false,
  workspaces: [],
  gauges: { cpu_percent: 14, memory_percent: 38, pool_data_percent: 22 },
  alerts: [],
  paused: [],
  cores: 16,
  memoryGib: 64,
  diskGib: 900,
  ...extra,
});

const signedIn = { owner: true, signed_in: true };
const base = (): World => ({
  auth: signedIn,
  hub: "ok",
  machines: [],
  joining: [],
  approvals: [],
  accounts: [{ provider: "codex", name: "garden-plan", health: "ok" }],
  modelsOn: true,
  update: "none",
  relayMs: 150,
  startSeconds: 0,
  starting: {},
  t3: {},
});

/** A quiet, healthy garden: the screen most owners see most days. */
function normal(): World {
  return {
    ...base(),
    machines: [
      machine(HUB, "Carrot", {
        role: "hub",
        model: "Burdock Cube 9",
        workspaces: [
          workspace("shop", "Running"),
          workspace("atlas-api", "Stopped", { size: "128GiB", cpus: "8", memory: "16GiB" }),
        ],
        gauges: { cpu_percent: 31, memory_percent: 52, pool_data_percent: 41 },
      }),
      machine(SECOND, "Pumpkin", {
        workspaces: [
          workspace("field-notes", "Running", { whole_machine: true, cpus: "14", memory: "56GiB" }),
        ],
        gauges: { cpu_percent: 64, memory_percent: 71, pool_data_percent: 18 },
      }),
      machine(THIRD, "Garlic", {
        model: "Tansy Book 14",
        workspaces: [workspace("sketches", "Stopped")],
        gauges: { cpu_percent: 3, memory_percent: 19, pool_data_percent: 9, battery_percent: 88 },
        cores: 8,
        memoryGib: 16,
        diskGib: 400,
      }),
    ],
  };
}

/** A hub that has just been claimed: one machine, nothing connected, nothing created. */
function empty(): World {
  return {
    ...base(),
    accounts: [],
    modelsOn: false,
    machines: [
      machine(HUB, "Carrot", {
        role: "hub",
        model: "Burdock Cube 9",
        gauges: { cpu_percent: 2, memory_percent: 11, pool_data_percent: 1 },
      }),
    ],
  };
}

async function approval(node: string, kind: string, target: string, parameters: Record<string, string>) {
  const operation = {
    kind,
    node,
    target,
    parameters,
    id: Array.from({ length: 32 }, (_, i) => (kind.length * 7 + target.length * 13 + i * 5) % 256),
    expires: Math.floor(Date.now() / 1000) + 600,
  };
  return { node, canonical: { operation, digest: hex(await operationDigest(operation)) } };
}

/** What a frost does on the machine: every agent stops, and the workspaces that ran are frozen. */
export function frost(m: Machine) {
  m.frozen = true;
  for (const w of m.workspaces) if (w.state === "Running") w.state = "Frozen";
}

/** The request the hub prepares when the owner asks for models to be turned on. */
export async function modelRoute(world: World) {
  const row = await approval(world.machines[0]?.node ?? HUB, "model-route", "broker", {
    broker_config: JSON.stringify({ route: "subscription" }),
  });
  world.approvals = [...world.approvals, row];
  return row.canonical;
}

/** Things that need the owner: approvals, an offline machine, a full disk, a frost. */
async function attention(): Promise<World> {
  const world = normal();
  const [hub, second, third] = world.machines as [Machine, Machine, Machine];
  hub.gauges.pool_data_percent = 93;
  hub.alerts = ["pool"];
  frost(second);
  second.paused = ["field-notes"];
  third.seenAgo = 3 * 86400;
  third.alerts = ["node_offline"];
  world.update = "available";
  world.approvals = [
    await approval(HUB, "restore", "atlas-api", { snapshot: "clean-20261220", scope: "workspace" }),
    await approval(SECOND, "thaw", "node", { epoch: "7" }),
  ];
  return world;
}

/** Every machine but the hub stopped reporting three weeks ago. */
function stale(): World {
  const world = normal();
  for (const m of world.machines) if (m.role !== "hub") m.seenAgo = 21 * 86400;
  return world;
}

/** Twelve machines, with the longest names the product allows. */
function many(): World {
  const names = [
    "Carrot",
    "Pumpkin",
    "Garlic",
    "Onion",
    "Potato",
    "Tomato",
    "Broccoli",
    "Mushroom",
    "Pepper",
    "Corn",
    "north-greenhouse-rack-seven-pumpkin-patch",
    "Leaf",
  ];
  return {
    ...base(),
    machines: names.map((name, i) =>
      machine(i === 0 ? HUB : id((i + 16).toString(16).padStart(2, "0")), name, {
        role: i === 0 ? "hub" : "node",
        model: i % 3 === 0 ? "Burdock Cube 9" : i % 3 === 1 ? "Yarrow Tower T40" : "Tansy Book 14",
        workspaces:
          i % 4 === 3
            ? []
            : [
                workspace(
                  i === 1 ? "quarterly-ledger-reconciliation-service" : `project-${i}`,
                  i % 2 ? "Running" : "Stopped",
                ),
                ...(i % 5 === 0 ? [workspace(`scratch-${i}`, "Stopped")] : []),
              ],
        gauges: {
          cpu_percent: (i * 17) % 90,
          memory_percent: 20 + ((i * 11) % 60),
          pool_data_percent: 5 + ((i * 7) % 70),
        },
      }),
    ),
  };
}

/** 64 hex characters that look like a fingerprint and are the same on every run. */
export const print = (seed: string) =>
  Array.from({ length: 16 }, (_, i) =>
    ((Number.parseInt(seed, 16) * (i * 2 + 1) * 40503 + i * 9973) % 65536).toString(16).padStart(4, "0"),
  ).join("");
const asking = (seed: string, model: string, extra: Partial<Joining> = {}): Joining => ({
  fingerprint: print(seed),
  model,
  disk_serial: `FIXTURE-${seed.toUpperCase()}`,
  state: "Awaiting approval",
  address: null,
  name: "",
  ...extra,
});
/** One spare PC was started from the stick and waits for the owner. */
function joining(): World {
  return { ...normal(), joining: [asking("3f9c", "Sorrel Desk 3")] };
}
/** Several at once: two from the stick, one only seen on the network, one already approved. */
function joiningSeveral(): World {
  return {
    ...normal(),
    joining: [
      asking("3f9c", "Sorrel Desk 3"),
      asking("70be", "Yarrow Tower T40"),
      asking("c41d", "Tansy Book 14", { state: "Discovered", address: "192.0.2.50:4761" }),
      asking("9a02", "Burdock Cube 9", { state: "Delivered", name: "Onion" }),
    ],
  };
}

/**
 * `veg machine add` has just set up a PC the owner keeps using: it waits for the one approval.
 * Another machine was only seen on the network, and Garlic runs inside a laptop that is asleep.
 */
function kept(): World {
  const world = normal();
  const third = world.machines[2] as Machine;
  third.keptIn = "garlic-laptop";
  third.seenAgo = 3 * 3600;
  return {
    ...world,
    joining: [
      asking("3f9c", "sorrel-desk (inside Tumbleweed)", { disk_serial: "VEGPC-3F9C2A771B04" }),
      asking("c41d", "Tansy Book 14", { state: "Discovered", address: "192.0.2.50:4761" }),
    ],
  };
}

export const scenarios = {
  normal: async () => normal(),
  empty: async () => empty(),
  attention,
  stale: async () => stale(),
  many: async () => many(),
  joining: async () => joining(),
  "joining-several": async () => joiningSeveral(),
  kept: async () => kept(),
  /** Nobody has registered a passkey yet. */
  unclaimed: async () => ({ ...empty(), auth: { owner: false, signed_in: false } }),
  /** An owner exists but this browser has no session. */
  "signed-out": async () => ({ ...empty(), auth: { owner: true, signed_in: false } }),
  /** The hub accepts the connection and then never answers. */
  hung: async () => ({ ...normal(), hub: "hang" as const }),
  /** Nothing is listening. */
  unreachable: async () => ({ ...normal(), hub: "down" as const }),
  /** No machine can fetch the release list. */
  "no-releases": async () => ({ ...normal(), update: "unreachable" as const }),
  /** A fleet update part-way: one machine done, one restarting, the hub waiting its turn. */
  updating: async () => ({ ...normal(), update: "running" as const }),
  /** A download failed on one machine, and the others were put back. */
  "update-failed": async () => ({ ...normal(), update: "failed" as const }),
  /** One machine did not start cleanly on the new version and went back by itself. */
  "update-rolled-back": async () => ({ ...normal(), update: "rolled-back" as const }),
  /** The hub restarted during the first download and lost track of the update. */
  "update-interrupted": async () => ({ ...normal(), update: "interrupted" as const }),
} satisfies Record<string, () => Promise<World>>;
export type Scenario = keyof typeof scenarios;

const now = () => Math.floor(Date.now() / 1000);
const seen = (m: Machine) => (m.seenAgo === null ? undefined : now() - m.seenAgo);
// The hub's own rule: a machine silent for two minutes is offline.
export const offline = (m: Machine) => m.role !== "hub" && (m.seenAgo === null || m.seenAgo >= 120);

/** As the hub lists them: the machines it let in, marked as members, then the hub's own. */
export function nodes(world: World): NodeRow[] {
  const rows: NodeRow[] = world.machines.map((m) => ({
    node: m.node,
    name: m.name,
    role: m.role,
    state: offline(m) ? "Offline" : "Ready",
    ...(seen(m) === undefined ? {} : { last_seen: seen(m) as number }),
    ...(m.role === "hub" ? {} : { member: true }),
  }));
  // Every machine the hub knows is a row, the ones still asking to join too: not a member, in
  // the state its request is in, and without a name until the owner gives it one.
  for (const m of world.joining)
    rows.push({
      node: `node-${m.fingerprint.slice(0, 58)}`,
      name: m.name,
      role: "node",
      state: m.state,
      member: false,
    });
  // The hub keeps them in a map: they come out in the order of their ids.
  return rows.sort((a, b) => (a.node < b.node ? -1 : 1));
}

/**
 * The hub's record of each machine it let in. The machine list carries no hardware model: Canopy
 * finds it here, by the fingerprint a machine's id is cut from. The hub's own machine was never
 * let in by anyone, so it is not in this list.
 */
export function adoption(world: World) {
  const joined = world.machines
    .filter((m) => m.role !== "hub")
    .map((m) => ({
      fingerprint: m.node.slice(5).padEnd(64, m.node.slice(5, 7)),
      public_key: [] as number[],
      state: "Ready",
      // A machine inside a PC the owner keeps using is told apart by its disk serial, and its model
      // names that PC: both come from the virtual machine `veg machine add` starts.
      model: m.keptIn ? `${m.keptIn} (inside Tumbleweed)` : m.model,
      disk_serial: `${m.keptIn ? "VEGPC" : "FIXTURE"}-${m.node.slice(5, 9).toUpperCase()}`,
      name: m.name,
      address: null as string | null,
    }));
  const asking = world.joining.map(({ away: _, ...m }) => ({ ...m, public_key: Array(32).fill(7) }));
  return [...joined, ...asking];
}

const label = (name: string) => name.split(" ")[0]?.toLowerCase() ?? "";
/**
 * POST /owner/adoption/prepare, with the hub's own refusals: 400 for a selection it cannot use,
 * 409 for a taken name or a stick machine that is not connected. Both come without a body.
 */
export function prepareJoin(world: World, machines: Record<string, string> | undefined) {
  const wanted = Object.entries(machines ?? {});
  if (!wanted.length || wanted.length > 64) return 400;
  const labels = new Set<string>();
  for (const [fingerprint, name] of wanted) {
    const row = world.joining.find((m) => m.fingerprint === fingerprint);
    if (!row || !["Discovered", "Awaiting approval"].includes(row.state)) return 400;
    if (!/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label(name))) return 400;
    if (row.address === null && row.away) return 409;
    if (labels.has(label(name)) || world.machines.some((m) => label(m.name) === label(name))) return 409;
    labels.add(label(name));
  }
  const operation = {
    kind: "adopt",
    node: "batch",
    target: "fleet",
    parameters: Object.fromEntries(wanted.map(([fingerprint], i) => [fingerprint, `${i}d`.repeat(32)])),
    id: Array.from({ length: 32 }, (_, i) => (wanted.length * 11 + i * 3) % 256),
    expires: now() + 300,
  };
  return {
    envelope_sizes: Object.fromEntries(wanted.map(([fingerprint]) => [fingerprint, 11_400])),
    operation,
    digest: "ab".repeat(32),
    machines: Object.fromEntries(
      wanted.map(([fingerprint, name]) => {
        const row = world.joining.find((m) => m.fingerprint === fingerprint) as Joining;
        return [
          fingerprint,
          {
            fingerprint,
            name,
            hostname: label(name),
            model: row.model,
            disk_serial: row.disk_serial,
            node_id: `node-${fingerprint.slice(0, 58)}`,
            owner_ssh_keys: [
              "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFixtureOwnerKeyFixtureOwnerKeyFixtureOwn owner",
            ],
          },
        ];
      }),
    ),
  };
}

export function metricNodes(world: World): Ok<"/owner/metrics", "get"> {
  return world.machines.flatMap((m) =>
    seen(m) === undefined ? [] : [{ node: m.node, last_seen: seen(m) as number }],
  );
}

/** The hub numbers alerts across the whole garden, so no two machines share one. */
export const alertId = (m: Machine, index = 0) =>
  [...m.node].reduce((sum, c) => (sum * 31 + c.charCodeAt(0)) % 9000, 7) * 10 + index + 3;
export function nodeMetrics(m: Machine): NodeMetrics {
  const last = m.readingsAgo === undefined ? (seen(m) ?? now()) : now() - m.readingsAgo;
  // The rollup store keeps a machine's last samples after it goes quiet.
  const points = Array.from({ length: 6 }, (_, i) => ({
    observed_at: last - (5 - i) * 60,
    metrics: { ...m.gauges, cpu_percent: Math.max(1, m.gauges.cpu_percent - (5 - i)) },
  }));
  return {
    node: m.node,
    trust: "untrusted",
    workspace: null,
    workspaces: m.workspaces.map((w) => w.name),
    points,
    // `alerts` is the machine's history, oldest first: what is wrong now and what was. Every
    // machine but the hub was once away for a while and came back.
    alerts: [
      ...(m.role === "hub"
        ? []
        : (["node_offline", "node_recovered"] as const).map((rule, i) => ({
            id: alertId(m, i - 2),
            node: m.node,
            observed_at: last - 86400 + i * 600,
            rule,
            workspace: "",
          }))),
      ...m.alerts.map((rule, i) => ({
        id: alertId(m, i),
        node: m.node,
        observed_at: last,
        rule,
        workspace: rule === "stuck_vm" ? `ws-${m.hung}` : rule === "workspace_off" ? `ws-${m.off}` : "",
      })),
    ],
    active_alerts: m.alerts.map((rule, i) => ({
      id: alertId(m, i),
      last_seen: rule === "node_offline" ? last : null,
      metrics: {},
      node: m.node,
      observed_at: last,
      rule,
      workspace: rule === "stuck_vm" ? `ws-${m.hung}` : rule === "workspace_off" ? `ws-${m.off}` : "",
    })),
  };
}

export function startWork(world: World, m: Machine): StartWork {
  const used = m.workspaces.reduce((n, w) => n + Number(w.cpus ?? 0), 0);
  const whole = m.workspaces.find((w) => w.whole_machine)?.name ?? null;
  const vcpu = Math.max(0, m.cores - 2 - used);
  const memory = Math.max(
    0,
    m.memoryGib - 8 - m.workspaces.reduce((n, w) => n + Number.parseInt(w.memory ?? "0", 10), 0),
  );
  return {
    frozen: m.frozen,
    availability_error: null,
    template: "ubuntu-26.04",
    resource_availability: {
      size_gib: m.diskGib,
      vcpu,
      memory_gib: memory,
      host_vcpu: 2,
      host_memory_gib: 8,
      total_vcpu: m.cores,
      total_memory_gib: m.memoryGib,
    },
    whole_machine_available: m.workspaces.length === 0,
    whole_machine: whole,
    defaults: { size_gib: Math.min(64, m.diskGib), vcpu: Math.min(4, vcpu), memory_gib: Math.min(8, memory) },
    capacity: {
      size_gib: Math.min(1024, m.diskGib),
      vcpu: Math.min(64, vcpu),
      memory_gib: Math.min(256, memory),
    },
    workspaces: m.workspaces,
    windows_pilots: [],
    windows_template: null,
    workspace_listing: "available",
    ...(world.oldRelease
      ? {}
      : {
          operations: Object.entries(world.starting)
            .filter(([key]) => key.startsWith(`${m.node}/`))
            .map(([key, started_at]) => ({
              workspace: key.slice(m.node.length + 1),
              action: "start",
              started_at,
              waited: Math.max(0, now() - started_at),
            })),
        }),
    workspace_status: { state: m.workspaces.length ? "done" : "not started", reason: "" },
    // The hub's machine knows whether models are on. Any other machine only knows that the hub's
    // relay answers: it says "done" with no account connected at all.
    chatgpt:
      m.role !== "hub"
        ? {
            managed_by_hub: true,
            state: "done",
            reason: "Uses the shared hub subscriptions. Sign in to providers once on the hub.",
          }
        : {
            state: world.modelsOn
              ? "done"
              : world.accounts.some((account) => account.provider === "codex")
                ? "in progress"
                : "not started",
            reason: world.modelsOn
              ? "Connected. Canopy does not check whether your subscription is active."
              : "Sign in to connect ChatGPT.",
          },
    t3: {
      state: m.workspaces.length ? "in progress" : "not started",
      reason: "Open the workspace’s Set up tab to connect with T3 Code.",
    },
  };
}

const digest = (c: string) => `sha256:${c.repeat(64)}`;
const ROLLED_BACK =
  "This machine did not start cleanly on the new version, so it went back to the previous one by itself.";
/**
 * The hub's record of a fleet update, written as `fresh`, `set_phase` and `fail` write it in
 * crates/veg-hub/src/api/updates.rs: members in order, the hub last, each with the phases it has
 * been through and when.
 */
export function rollout(world: World) {
  if (!["running", "failed", "rolled-back", "interrupted"].includes(world.update)) return null;
  const t = now();
  const began = t - 540;
  const order = [
    ...world.machines.filter((m) => m.role !== "hub"),
    ...world.machines.filter((m) => m.role === "hub"),
  ];
  const span = (from: number, to: number | null) => ({
    started_at: began + from,
    finished_at: to === null ? null : began + to,
  });
  const node = (
    m: Machine,
    phase: string,
    since: number,
    phases: Record<string, unknown>,
    reason: string | null = null,
  ) => ({
    node: m.node,
    phase,
    since: began + since,
    reason,
    phases: { verifying: span(0, 6), ...phases },
  });
  const [first, second, ...rest] = order as [Machine, Machine, ...Machine[]];
  const staged = { downloading: span(6, 200) };
  const done = { ...staged, restarting: span(210, 330) };
  const base = {
    target: { version: "2026.12.2", image_digest: digest("2") },
    operation_digest: "d".repeat(64),
    hub: HUB,
    started_at: began,
    updated_at: t - 4,
  };
  // Seen on a real fleet: the record stops where the hub was, with every machine left in the
  // phase it had, and says why in `error`.
  if (world.update === "interrupted")
    return {
      ...base,
      state: "interrupted",
      finished_at: began + 30,
      updated_at: began + 7,
      current: null,
      failure: null,
      error: "The hub restarted during the update; check each machine.",
      nodes: [
        node(first, "downloading", 7, { verifying: span(0, 7), downloading: span(7, null) }),
        node(second, "waiting", 5, { verifying: span(0, 5) }),
        ...rest.map((m) => node(m, "waiting", 6, {})),
      ],
    };
  if (world.update === "running")
    return {
      ...base,
      state: "applying",
      finished_at: null,
      current: second.node,
      failure: null,
      nodes: [
        node(first, "healthy", 330, done),
        node(second, "restarting", 340, { ...staged, restarting: span(340, null) }),
        ...rest.map((m) => node(m, "downloaded", 200, staged)),
      ],
    };
  if (world.update === "failed") {
    // The hub's words for a download that failed (`stage_reason`).
    const reason =
      "Downloading the new system image failed. Check this machine's network and free disk space, then try again.";
    return {
      ...base,
      state: "failed",
      finished_at: t - 4,
      current: second.node,
      failure: { node: second.node, step: "downloading", reason },
      nodes: [
        node(first, "undone", 130, staged),
        node(second, "failed", 120, { downloading: span(6, 120) }, reason),
        ...rest.map((m) => node(m, "undone", 132, { downloading: span(6, 120) })),
      ],
    };
  }
  return {
    ...base,
    state: "failed",
    finished_at: t - 4,
    current: second.node,
    failure: { node: second.node, step: "restarting", reason: ROLLED_BACK },
    nodes: [
      node(first, "healthy", 330, done),
      node(second, "rolled_back", 530, { ...staged, restarting: span(340, 530) }, ROLLED_BACK),
      ...rest.map((m) => node(m, "undone", 534, staged)),
    ],
  };
}

export function updates(world: World): UpdateRow[] {
  const offered = world.update !== "none";
  // The hub asks every row of its machine list, in that order. One it cannot ask is a row with
  // the reason, not a missing row: a machine that has not joined is "unknown node".
  return nodes(world).map((row) => {
    const m = world.machines.find((machine) => machine.node === row.node);
    if (!m) return { node: row.node, name: row.name, error: "unknown node", rollout: null };
    return offline(m) || world.update === "unreachable"
      ? {
          node: m.node,
          name: m.name,
          error: offline(m) ? "node is offline" : "release download failed",
          rollout: null,
        }
      : {
          node: m.node,
          name: m.name,
          result: {
            current_version: "2026.12.1",
            current_digest: digest("1"),
            available: offered,
            reason: offered ? null : "already installed",
            checked_at: now() - 900,
            target: offered
              ? {
                  version: "2026.12.2",
                  image_digest: digest("2"),
                  image: `ghcr.io/itsvej/vegetableos@${digest("2")}`,
                  manifest_digest: "9f".repeat(32),
                  created: "2026-12-22T09:00:00Z",
                }
              : { version: "2026.12.1", image_digest: digest("1") },
            progress: { state: "available" },
            preflight: {
              // A frosted machine is not updated: the owner thaws it first. The machine names
              // each workspace the frost froze, and then the frost itself.
              blockers: [
                ...m.workspaces
                  .filter((w) => w.state === "Frozen")
                  .map((w) => ({ code: "workspace_frozen", workspace: w.name })),
                ...(m.frozen ? [{ code: "frost" }] : []),
              ],
              will_stop: m.workspaces.filter((w) => w.state === "Running").map((w) => w.name),
            },
            rollout: null,
          },
        };
  });
}

export const instructions = (world: World): components["schemas"]["Instructions"] => ({
  agents: "Prefer small, reviewed changes. Ask before deleting data.\n",
  revision: "r7",
  skills: [],
  machines: Object.fromEntries(world.machines.map((m) => [m.node, { revision: "r7", status: "delivered" }])),
  store_error: null,
  workspace_agents: {},
});

export function tasks(world: World): components["schemas"]["Projection"] {
  return world.machines.map((m) => ({
    node: m.node,
    items: m.workspaces.filter((w) => w.state === "Running").map((w) => ({ name: w.name, state: "active" })),
  }));
}
