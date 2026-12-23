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
  model?: string;
  last_seen?: number;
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
};
export type World = {
  auth: { owner: boolean; signed_in: boolean };
  /** How the owner API answers: normally, never (a hung hub), not at all, or with a proxy error page. */
  hub: "ok" | "hang" | "down" | "bad-gateway";
  /** Limit `hub` trouble to paths containing this text; every other path answers normally. */
  only?: string;
  machines: Machine[];
  approvals: Queue;
  accounts: { provider: string; name: string; health?: string; quota?: string }[];
  update: "none" | "available";
  /** Seconds a workspace start takes. The request is held that long, as the real hub holds it. */
  startSeconds: number;
  /** Starts end with the workspace still stopped, as when the machine refuses or fails. */
  failStarts?: boolean;
  /** A proxy in front of the hub gives up on a held request after this many seconds. */
  proxySeconds?: number;
  /** Starts in flight, by "node/name", with their start time in epoch seconds. */
  starting: Record<string, number>;
  t3: Record<string, "idle" | "waiting" | "connected">;
};

const id = (seed: string) => `node-${seed.repeat(29)}`;
export const HUB = id("a1");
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
  approvals: [],
  accounts: [{ provider: "codex", name: "garden-plan", health: "ok" }],
  update: "none",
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

/** Things that need the owner: approvals, an offline machine, a full disk, a frost. */
async function attention(): Promise<World> {
  const world = normal();
  const [hub, second, third] = world.machines as [Machine, Machine, Machine];
  hub.gauges.pool_data_percent = 93;
  hub.alerts = ["pool"];
  second.frozen = true;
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

export const scenarios = {
  normal: async () => normal(),
  empty: async () => empty(),
  attention,
  stale: async () => stale(),
  many: async () => many(),
  /** Nobody has registered a passkey yet. */
  unclaimed: async () => ({ ...empty(), auth: { owner: false, signed_in: false } }),
  /** An owner exists but this browser has no session. */
  "signed-out": async () => ({ ...empty(), auth: { owner: true, signed_in: false } }),
  /** The hub accepts the connection and then never answers. */
  hung: async () => ({ ...normal(), hub: "hang" as const }),
  /** Nothing is listening. */
  unreachable: async () => ({ ...normal(), hub: "down" as const }),
} satisfies Record<string, () => Promise<World>>;
export type Scenario = keyof typeof scenarios;

const now = () => Math.floor(Date.now() / 1000);
const seen = (m: Machine) => (m.seenAgo === null ? undefined : now() - m.seenAgo);
// The hub's own rule: a machine silent for two minutes is offline.
const offline = (m: Machine) => m.role !== "hub" && (m.seenAgo === null || m.seenAgo >= 120);

export function nodes(world: World): NodeRow[] {
  return world.machines.map((m) => ({
    node: m.node,
    name: m.name,
    role: m.role,
    model: m.model,
    state: offline(m) ? "Offline" : "Ready",
    ...(seen(m) === undefined ? {} : { last_seen: seen(m) as number }),
  }));
}

export function metricNodes(world: World): Ok<"/owner/metrics", "get"> {
  return world.machines.flatMap((m) =>
    seen(m) === undefined ? [] : [{ node: m.node, last_seen: seen(m) as number }],
  );
}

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
    alerts: m.alerts.map((rule, i) => ({ id: i + 1, node: m.node, observed_at: last, rule, workspace: "" })),
    active_alerts: m.alerts.map((rule, i) => ({
      id: i + 1,
      last_seen: rule === "node_offline" ? last : null,
      metrics: {},
      node: m.node,
      observed_at: last,
      rule,
      workspace: "",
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
  const connected = world.accounts.length > 0;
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
    operations: Object.entries(world.starting)
      .filter(([key]) => key.startsWith(`${m.node}/`))
      .map(([key, started_at]) => ({
        workspace: key.slice(m.node.length + 1),
        action: "start",
        started_at,
        waited: Math.max(0, now() - started_at),
      })),
    workspace_status: { state: m.workspaces.length ? "done" : "not started", reason: "" },
    chatgpt: {
      managed_by_hub: m.role !== "hub",
      state: connected ? "done" : "not started",
      reason: connected
        ? "Connected. Canopy does not check whether your subscription is active."
        : "Sign in to connect ChatGPT.",
    },
    t3: {
      state: m.workspaces.length ? "in progress" : "not started",
      reason: "Open the workspace’s Set up tab to connect with T3 Code.",
    },
  };
}

export function updates(world: World): UpdateRow[] {
  const digest = (c: string) => `sha256:${c.repeat(64)}`;
  return world.machines
    .filter((m) => !offline(m))
    .map((m) => ({
      node: m.node,
      name: m.name,
      result: {
        current_version: "2026.12.1",
        current_digest: digest("1"),
        available: world.update === "available",
        reason: null,
        checked_at: now() - 900,
        target:
          world.update === "available"
            ? { version: "2026.12.2", image_digest: digest("2") }
            : { version: "2026.12.1", image_digest: digest("1") },
        progress: { state: "idle" },
        preflight: {
          blockers: [],
          will_stop: m.workspaces.filter((w) => w.state === "Running").map((w) => w.name),
        },
      },
    }));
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
