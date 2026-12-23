import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { ApiError, type Assertion, api, type Pending, request } from "@/lib/api";
import { hex, validateOperation, verifiedChallenge, visibleText } from "@/lib/approval";
import { adoptionQuery, useMachines } from "@/lib/machines";
import { saveCredentialId, signOperation, storedCredentialId } from "@/lib/passkey";
import { Button } from "./ui/button";
import { VegIcon } from "./vegetables";

type LegacyRollout = { state: string; error?: string; undo_failures?: string[] };
type Blocker = { code: string; workspace?: string };
export type UpdateRow = {
  /** The hub sends null on every row while no rollout exists. */
  rollout?: LegacyRollout | null;
  node: string;
  name: string;
  error?: string;
  result?: {
    current_version: string;
    current_digest: string;
    available: boolean;
    /** Only 0.1.0-beta.23 and older send this. False: it refuses updates until it has restarted. */
    resumable?: boolean;
    reason?: string | null;
    checked_at: number;
    target: { version: string; image_digest: string; manifest_digest?: string };
    /** `restarted` maps each workspace the last update stopped to how its automatic start went. */
    progress: {
      state: string;
      error?: string;
      restarted?: Record<string, string>;
      pending_health?: boolean;
      target?: { version: string };
    };
    preflight?: { blockers?: Blocker[]; will_stop?: string[] } | null;
    rollout?: LegacyRollout | null;
  };
};
type Phase =
  | "verifying"
  | "waiting"
  | "downloading"
  | "downloaded"
  | "restarting"
  | "healthy"
  | "failed"
  | "undone"
  | "undo_failed"
  | "rolled_back";
type RolloutNode = {
  node: string;
  phase: Phase;
  since: number;
  reason?: string | null;
  phases?: Partial<Record<Phase, { started_at: number; finished_at?: number | null }>>;
};
export type Rollout = {
  // The hub's states, plus whatever an older hub embeds in GET /owner/updates rows.
  state: string;
  target?: { version: string; image_digest: string };
  operation_digest?: string;
  started_at?: number;
  updated_at?: number;
  finished_at?: number | null;
  current?: string | null;
  hub?: string;
  nodes?: RolloutNode[];
  failure?: { node: string; step: string; reason: string } | null;
  error?: string;
  undo_failures?: string[];
};
type UpdateProgress = { rollout: Rollout | null; pending: boolean; now: number };

export const updatePlan = () => request("GET", "/owner/updates") as Promise<UpdateRow[]>;
const planQuery = {
  queryKey: ["updates"],
  queryFn: updatePlan,
  retry: false,
  staleTime: 300000,
  refetchInterval: 300000,
} as const;

const blockers = (row: UpdateRow) => row.result?.preflight?.blockers ?? [];
const stuck = (row: UpdateRow) =>
  row.result?.resumable === false && row.result.progress.pending_health === true;
/** Its download goes on after the rollout gave up on it. */
const downloading = (row: UpdateRow) =>
  row.result?.progress.state === "approved" && row.result.progress.pending_health === true;
const selectableUpdate = (row: UpdateRow) =>
  !!row.result?.available && !stuck(row) && !downloading(row) && blockers(row).length === 0;
const finished = (rollout: Rollout | null) =>
  !rollout || ["applied", "failed", "consume_refused", "interrupted"].includes(rollout.state);
const rolloutKey = (rollout: Rollout) => `${rollout.started_at ?? 0}:${rollout.operation_digest ?? ""}`;

/** Anything that is not the progress document (an older hub, a proxy page) counts as no answer. */
function readProgress(data: unknown): UpdateProgress | null {
  if (!data || typeof data !== "object" || Array.isArray(data) || !("rollout" in data)) return null;
  const value = data as Partial<UpdateProgress>;
  const rollout =
    value.rollout && typeof value.rollout === "object" && typeof value.rollout.state === "string"
      ? value.rollout
      : null;
  return {
    rollout,
    pending: value.pending === true,
    now: typeof value.now === "number" ? value.now : Date.now() / 1000,
  };
}
/** The cheap progress route never contacts machines, so it can be polled closely. */
function useUpdateProgress(active = false) {
  return useQuery({
    queryKey: ["update-progress"],
    queryFn: async () => readProgress(await request("GET", "/owner/updates/progress")),
    retry: false,
    refetchInterval: (query) => (active || !finished(query.state.data?.rollout ?? null) ? 2000 : 15000),
  });
}
const DISMISSED = "veg-update-dismissed";
/** The last finished rollout the owner has put away, shared with the sidebar badge. */
function useDismissed() {
  const client = useQueryClient();
  const stored = useQuery({
    queryKey: ["update-dismissed"],
    queryFn: () => {
      try {
        return localStorage.getItem(DISMISSED) ?? "";
      } catch {
        return "";
      }
    },
    staleTime: Number.POSITIVE_INFINITY,
  });
  return [
    stored.data ?? "",
    (key: string) => {
      try {
        localStorage.setItem(DISMISSED, key);
      } catch {
        /* Storage is optional. */
      }
      client.setQueryData(["update-dismissed"], key);
    },
  ] as const;
}

const WEIGHT = { verify: 2, download: 5, restart: 4 };
const mean = (values: number[]) =>
  values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : undefined;
function measured(nodes: RolloutNode[], phase: Phase) {
  return mean(
    nodes.flatMap((node) => {
      const span = node.phases?.[phase];
      return span?.finished_at && span.finished_at > span.started_at
        ? [span.finished_at - span.started_at]
        : [];
    }),
  );
}
/**
 * Honest progress: finished steps count in full; the one running step eases towards
 * (never onto) its end, so the bar only crosses a boundary when the hub reports it.
 */
export function rolloutProgress(rollout: Rollout, now: number) {
  const nodes = rollout.nodes ?? [];
  const typical = {
    verify: 5,
    download: measured(nodes, "downloading") ?? 210,
    restart: measured(nodes, "restarting") ?? 120,
  };
  let done = 0;
  let eased = 0;
  let remaining = 0;
  let slow = false;
  const run = (unit: keyof typeof WEIGHT, since: number) => {
    const elapsed = Math.max(0, now - since);
    eased += WEIGHT[unit] * 0.9 * (1 - Math.exp(-elapsed / (typical[unit] * 0.7)));
    remaining += Math.max(0, typical[unit] - elapsed);
    if (elapsed > typical[unit] * 2) slow = true;
  };
  if (rollout.state === "consuming") run("verify", rollout.started_at ?? now);
  else done += WEIGHT.verify;
  for (const node of nodes) {
    if (node.phase === "healthy") done += WEIGHT.download + WEIGHT.restart;
    else if (node.phase === "restarting") {
      done += WEIGHT.download;
      run("restart", node.since);
    } else if (node.phase === "downloaded") {
      done += WEIGHT.download;
      remaining += typical.restart;
    } else if (node.phase === "downloading") {
      run("download", node.since);
      remaining += typical.restart;
    } else if (node.phase === "waiting" || node.phase === "verifying")
      remaining += typical.download + typical.restart;
    else if (node.phases?.downloading?.finished_at) done += WEIGHT.download;
  }
  const total = WEIGHT.verify + nodes.length * (WEIGHT.download + WEIGHT.restart);
  const percent =
    rollout.state === "applied"
      ? 100
      : nodes.length
        ? Math.min(99, Math.floor((100 * (done + eased)) / total))
        : null;
  const eta = slow
    ? "Taking longer than usual. Still working."
    : remaining < 60
      ? "less than a minute left"
      : `about ${Math.ceil(remaining / 60)} min left`;
  return { percent, eta, slow };
}

const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;
const clockText = (seconds: number) => {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
};
const listed = (names: string[]) =>
  names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;

/** Known hub and machine refusals in plain words; anything else is shown verbatim. */
export function friendlyReason(reason: string, machine?: string, source = "The hub said") {
  let text = reason.replace(/^Error:\s*/, "").trim();
  let name = machine;
  const prefixed = /^([^:]{1,64}): (.+)$/s.exec(text);
  if (prefixed && !machine) {
    name = prefixed[1];
    text = prefixed[2] ?? text;
  }
  const who = visibleText(name || "A machine", true);
  const workspace = /workspace (\S+) is frozen/.exec(text)?.[1];
  if (/cancel/i.test(text)) return "No changes made. The passkey prompt was closed.";
  if (/already running/.test(text)) return "An update is already under way.";
  if (/do(es)? not agree/.test(text)) return "Your machines see different releases. Check again in a minute.";
  if (/expired/.test(text)) return "That request expired before it was approved. Nothing changed.";
  if (/offline|unreachable/i.test(text))
    return `${who} is offline. Turn it on, or update the others without it.`;
  if (/frozen|thaw/.test(text))
    return `${workspace ? visibleText(workspace, true) : "A workspace"} on ${who} is frozen. Thaw it before updating.`;
  if (/older than|not newer/.test(text)) return `${who} already runs this release or a newer one.`;
  if (/release download failed/.test(text))
    return `${who} could not fetch the list of releases. Check its internet connection.`;
  return `${source}: ${visibleText(text)}`;
}
const RESTARTED = new Set(["ok", "already_running", "not_found"]);
/** Workspaces the last update stopped that did not start again on their own. */
export function restartText(result: NonNullable<UpdateRow["result"]>) {
  return Object.entries(result.progress.restarted ?? {})
    .filter(([, status]) => !RESTARTED.has(status))
    .map(([workspace, status]) => {
      const name = visibleText(workspace, true);
      if (status === "pending") return `${name} is starting again after the update.`;
      if (status === "upgrade_required")
        return `${name} stayed stopped after the update: it needs a configuration upgrade. On the machine, run sudo veg-node workspace upgrade ${name}, then start it.`;
      if (status === "task_paused")
        return `${name} stayed stopped after the update: its task is paused. Clear the pause on the machine's sheet, under Frost and thaw, then start it.`;
      return `${name} didn't start again after the update. Start it from Workspaces.`;
    });
}
function blockerText(blocker: Blocker, machine: string) {
  if (blocker.code === "workspace_frozen")
    return `${visibleText(blocker.workspace || "A workspace", true)} on ${machine} is frozen. Thaw it before updating.`;
  return `${machine} has a workspace that is starting or stopping. Try again in a minute.`;
}

class Refusal extends Error {}
const MISMATCH = "This approval doesn't match what you selected. Nothing was signed.";
/** Sign only the exact batch the owner chose on this screen. */
async function verifyUpdate(pending: Pending, nodes: string[], rows: UpdateRow[]) {
  let matches = false;
  try {
    const op = pending?.operation;
    validateOperation(op);
    const chosen: unknown = JSON.parse(op.parameters.nodes ?? "null");
    matches =
      op.kind === "os-update" &&
      op.node === "batch" &&
      op.target === "fleet" &&
      Object.keys(op.parameters).sort().join(",") === "image_digest,manifest_digest,nodes,version" &&
      Array.isArray(chosen) &&
      chosen.length === nodes.length &&
      chosen.every((node, index) => node === nodes[index]) &&
      nodes.every((node) => {
        const target = rows.find((row) => row.node === node)?.result?.target;
        return (
          !!target &&
          target.version === op.parameters.version &&
          target.image_digest === op.parameters.image_digest &&
          target.manifest_digest === op.parameters.manifest_digest
        );
      });
  } catch {
    matches = false;
  }
  if (!matches) throw new Refusal(MISMATCH);
  try {
    await verifiedChallenge(pending);
  } catch (error) {
    throw new Refusal(
      /expir/.test(String(error))
        ? "This request has expired, or this device's clock disagrees with the hub. Nothing was signed."
        : MISMATCH,
    );
  }
}

type Summary = { version: string; names: string[]; stops: number; nodes: string[] };
type Flow =
  | { step: "idle" | "preparing" | "cancelled" | "submitting" | "submitted" | "unknown" }
  | { step: "awaiting" | "gesture"; pending: Pending }
  | { step: "refused"; message: string };

const Check = () => (
  <svg className="update-step-check" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M5 12.5 9.5 17 19 7.5" pathLength={1} />
  </svg>
);
const stepNames = [
  ["Approve", "Checking", "Approved"],
  ["Download", "Downloading", "Downloaded"],
  ["Restart", "Restarting", "Restarted"],
] as const;
type StepState = "pending" | "active" | "done" | "failed";
function stepStates(node: RolloutNode, verified: boolean): StepState[] {
  const after = (count: number, last?: StepState): StepState[] =>
    [0, 1, 2].map((index) => (index < count ? "done" : index === count && last ? last : "pending"));
  if (node.phase === "verifying") return after(0, "active");
  if (node.phase === "waiting") return after(verified ? 1 : 0);
  if (node.phase === "downloading") return after(1, "active");
  if (node.phase === "downloaded" || node.phase === "undo_failed") return after(2);
  if (node.phase === "restarting") return after(2, "active");
  if (node.phase === "healthy") return after(3);
  if (node.phase === "rolled_back") return after(2, "failed");
  if (node.phase === "undone") return after(1);
  return after(node.phases?.restarting ? 2 : node.phases?.downloading ? 1 : 0, "failed");
}

/**
 * The update check asks every machine, and a machine other than the hub answers one question per
 * visit, in the order asked. The badge is on every screen and is never what the owner came for,
 * so it asks after the screen's own questions have had their turn.
 */
const BADGE_WAITS_MS = 10_000;
export function UpdateBadge() {
  const [turn, setTurn] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setTurn(true), BADGE_WAITS_MS);
    return () => clearTimeout(timer);
  }, []);
  const plan = useQuery({ ...planQuery, enabled: turn });
  const progress = useUpdateProgress();
  const [dismissed] = useDismissed();
  const rollout = progress.data?.rollout ?? null;
  if (rollout && !finished(rollout)) {
    const nodes = rollout.nodes ?? [];
    return (
      <span className="update-badge" data-tone="busy">
        {nodes.length
          ? `Updating ${nodes.filter((node) => node.phase === "healthy").length}/${nodes.length}`
          : "Updating"}
      </span>
    );
  }
  if (progress.data?.pending) return <span className="update-badge">Needs passkey</span>;
  if (rollout && rollout.state !== "applied" && rolloutKey(rollout) !== dismissed)
    return (
      <span className="update-badge" data-tone="stopped">
        Update stopped
      </span>
    );
  if (rollout?.finished_at && (progress.data?.now ?? 0) - rollout.finished_at < 20)
    return (
      <span className="update-badge" data-tone="done">
        Updated
      </span>
    );
  return Array.isArray(plan.data) && plan.data.some((row) => row && selectableUpdate(row)) ? (
    <span className="update-badge">Update available</span>
  ) : null;
}

export function Updates() {
  const client = useQueryClient();
  const plan = useQuery(planQuery);
  const machines = useMachines();
  const hardware = useQuery(adoptionQuery);
  const [flow, setFlow] = useState<Flow>({ step: "idle" });
  const [summary, setSummary] = useState<Summary | null>(null);
  const [selection, setSelected] = useState<string[] | null>(null);
  const [clock, setClock] = useState(() => Date.now());
  const progress = useUpdateProgress(flow.step !== "idle");
  const [dismissed, dismiss] = useDismissed();
  const heading = useRef<HTMLHeadingElement>(null);
  const retry = useRef<HTMLButtonElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const watched = useRef("");
  const peak = useRef({ key: "", percent: 0 });

  const machineList = Array.isArray(machines.data) ? machines.data : [];
  // The hub answers for every machine it knows. One that has not joined has nothing to update.
  const planned = Array.isArray(plan.data)
    ? plan.data.filter((row) => row && row.error !== "unknown node")
    : [];
  // Before a rollout the hub is known from the machine list; during one the hub names it.
  const legacy = planned.map((row) => row.result?.rollout ?? row.rollout).find(Boolean) as
    | Rollout
    | undefined;
  const rollout = progress.data ? progress.data.rollout : (legacy ?? null);
  const hubNode = rollout?.hub ?? machineList.find((machine) => machine.role === "hub")?.node;
  const rows = [...planned].sort((a, b) => Number(a.node === hubNode) - Number(b.node === hubNode));
  const nameOf = (node: string) =>
    visibleText(
      planned.find((row) => row.node === node)?.name ||
        machineList.find((machine) => machine.node === node)?.name ||
        node,
      true,
    );
  const available = rows.filter(selectableUpdate).map((row) => row.node);
  const selected = (selection ?? available).filter((id) => available.includes(id)).sort();
  const selectedRows = rows.filter((row) => selected.includes(row.node));
  const release = rows.find((row) => row.result?.available)?.result?.target;
  const upToDate = (row: UpdateRow) =>
    !row.error &&
    !!row.result &&
    !row.result.available &&
    (!row.result.reason || row.result.reason === "already installed") &&
    !row.result.progress.error &&
    ["available", "healthy"].includes(row.result.progress.state);
  const current = rows.length > 0 && rows.every(upToDate);
  const versions = [...new Set(rows.flatMap((row) => (row.result ? [row.result.current_version] : [])))];
  // No machine could fetch the list of releases: one cause, said once, not once per machine.
  const unchecked = rows.length > 0 && rows.every((row) => /release download failed/.test(row.error ?? ""));

  const running = !!rollout && !finished(rollout);
  const key = rollout ? rolloutKey(rollout) : "";
  const hubNow = progress.data
    ? progress.data.now + Math.max(0, clock - progress.dataUpdatedAt) / 1000
    : clock / 1000;
  const showFinished =
    !!rollout &&
    !running &&
    key !== dismissed &&
    (rollout.state !== "applied" ||
      watched.current === key ||
      hubNow - (rollout.finished_at ?? rollout.updated_at ?? 0) < 600);
  const view = running
    ? "running"
    : showFinished && ["idle", "submitted", "unknown"].includes(flow.step)
      ? rollout?.state === "applied"
        ? "completed"
        : "stopped"
      : flow.step;
  const nodes = rollout?.nodes ?? [];
  const hubPhase = nodes.find((node) => node.node === rollout?.hub);
  const reconnecting =
    running &&
    (rollout?.state === "restarting_hub" ||
      (progress.isError &&
        (hubPhase?.phase === "restarting" ||
          (!!hubPhase && nodes.every((node) => node === hubPhase || node.phase === "healthy")))));

  useEffect(() => {
    if (!running && view !== "submitted") return;
    const timer = setInterval(() => setClock(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running, view]);
  useEffect(() => {
    if (!running) return;
    watched.current = key;
    // The hub has the rollout now; its record replaces the local approval steps.
    setFlow((value) => (value.step === "idle" ? value : { step: "idle" }));
  }, [running, key]);
  useEffect(() => {
    // One fresh release check when a watched rollout ends (also after the hub returns).
    if ((view === "completed" || view === "stopped") && watched.current === key) {
      void client.invalidateQueries({ queryKey: ["updates"] });
      void client.invalidateQueries({ queryKey: ["nodes"] });
    }
  }, [view, key, client]);
  const previous = useRef(view);
  useEffect(() => {
    const from = previous.current;
    previous.current = view;
    if (from === view) return;
    const inside = !document.activeElement || document.activeElement === document.body;
    if (view === "cancelled" || view === "refused") retry.current?.focus();
    // The passkey sheet returns focus unpredictably; put it back on the card.
    else if (["awaiting", "submitting"].includes(from) || card.current?.contains(document.activeElement))
      heading.current?.focus();
    else if (view === "completed" && inside) heading.current?.focus();
  }, [view]);

  const stopsOf = (row: UpdateRow) => row.result?.preflight?.will_stop ?? [];
  const forget = (pending: Pending) =>
    // Best effort: a request the owner walked away from should not linger in Approvals.
    api.dismissApproval(hex(Uint8Array.from(pending.operation.id))).catch(() => undefined);

  async function sign(pending: Pending, automatic: boolean) {
    setFlow({ step: "awaiting", pending });
    const asked = Date.now();
    let assertion: Awaited<ReturnType<typeof signOperation>>;
    try {
      assertion = await signOperation(pending, storedCredentialId());
    } catch (error) {
      const denied = error instanceof Error && error.name === "NotAllowedError";
      // A browser that wants a fresh click refuses at once; a person closing the sheet takes longer.
      if (denied && automatic && Date.now() - asked < 400) return setFlow({ step: "gesture", pending });
      void forget(pending);
      if (denied || /cancel/i.test(String(error))) return setFlow({ step: "cancelled" });
      return setFlow({ step: "refused", message: friendlyReason(String(error), undefined, "Passkey") });
    }
    setFlow({ step: "submitting" });
    try {
      await api.approve({ operation: pending.operation, assertion: assertion as Assertion });
      saveCredentialId(assertion.id);
      setFlow({ step: "submitted" });
    } catch (error) {
      // A 409 is a refusal with nothing changed. Anything else: the rollout may be running, so
      // never send the signed approval twice; watch the hub's progress instead.
      if (error instanceof ApiError && error.status === 409)
        setFlow({ step: "refused", message: friendlyReason(error.message) });
      else setFlow({ step: "unknown" });
    }
    await client.invalidateQueries({ queryKey: ["update-progress"] });
    void client.invalidateQueries({ queryKey: ["approvals"] });
  }
  async function start() {
    if (!selected.length) return;
    setSummary({
      version: release?.version ?? "",
      names: selectedRows.map((row) => nameOf(row.node)),
      stops: selectedRows.reduce((sum, row) => sum + stopsOf(row).length, 0),
      nodes: selected,
    });
    if (key) dismiss(key);
    setFlow({ step: "preparing" });
    let pending: Pending;
    try {
      pending = (await request("POST", "/owner/updates", { nodes: selected })) as Pending;
      await verifyUpdate(pending, selected, rows);
    } catch (error) {
      return setFlow({
        step: "refused",
        message:
          error instanceof Refusal
            ? error.message
            : error instanceof ApiError && [400, 409].includes(error.status)
              ? friendlyReason(error.message)
              : "The hub couldn't prepare the update. Try again in a moment.",
      });
    }
    if (navigator.userActivation?.isActive === false) return setFlow({ step: "gesture", pending });
    await sign(pending, true);
  }

  const version = visibleText(rollout?.target?.version ?? summary?.version ?? release?.version ?? "", true);
  const oldVersion = (node: string) =>
    visibleText(
      rows.find((row) => row.node === node)?.result?.current_version || "its previous version",
      true,
    );
  const measure = rollout ? rolloutProgress(rollout, hubNow) : null;
  let percent = measure?.percent ?? null;
  if (percent !== null) {
    // Never step backwards within one rollout, whatever the clocks do.
    if (peak.current.key !== key) peak.current = { key, percent: 0 };
    percent = peak.current.percent = Math.max(peak.current.percent, percent);
  }
  const activeNode =
    nodes.find((node) => node.node === rollout?.current) ??
    nodes.find((node) => ["downloading", "restarting"].includes(node.phase));
  const position = activeNode ? `${nodes.indexOf(activeNode) + 1} of ${nodes.length}` : "";
  const healthy = nodes.filter((node) => node.phase === "healthy").length;
  const inspect = nodes.find((node) => node.phase === "undo_failed");
  const hubAway = hubPhase ? hubNow - hubPhase.since : 0;

  let title = "Updates";
  let sentence = "";
  let pill: ReactNode = null;
  let announce = "";
  if (view === "running") {
    pill = <span className="state-pill update-pill-busy">Updating</span>;
    title = rollout?.state === "consuming" ? "Checking your approval" : `Updating to ${version}`;
    if (rollout?.state === "undoing") {
      title = "Stopping the update";
      sentence = "Something went wrong. Putting the other machines back safely.";
      announce = sentence;
    } else if (reconnecting) {
      announce = "Your hub is restarting. Canopy will be right back.";
    } else if (rollout?.state === "consuming") {
      sentence = "Each machine is checking your passkey.";
      announce = sentence;
    } else if (activeNode) {
      const verb = activeNode.phase === "restarting" ? "Restarting" : "Downloading to";
      sentence = `${verb} ${nameOf(activeNode.node)} (${position}) · ${measure?.eta}`;
      announce = `${verb} ${nameOf(activeNode.node)}, ${position}.`;
    } else sentence = rollout?.state === "applying" ? "Restarting machines one at a time." : "Preparing.";
  } else if (view === "completed") {
    title = "Your garden is up to date";
    const took = rollout?.finished_at && rollout.started_at ? rollout.finished_at - rollout.started_at : 0;
    sentence = `${nodes.length ? `${plural(nodes.length, "machine")} on` : "Now on"} VegetableOS ${version}${took > 0 ? ` · took ${Math.max(1, Math.round(took / 60))} min` : ""}`;
    announce = `${title}. ${sentence}`;
  } else if (view === "stopped") {
    pill = <span className="state-pill pending">Stopped</span>;
    if (rollout?.state === "interrupted") {
      title = "Update interrupted";
      sentence =
        "The hub restarted while the update was running and lost track of it. Check again to see where each machine is.";
      announce = `${title}. ${sentence}`;
    } else if (inspect || rollout?.undo_failures?.length) {
      title = `Update stopped. ${inspect ? nameOf(inspect.node) : "A machine"} needs a look`;
      sentence = "The downloaded version couldn't be removed. It may start at the machine's next restart.";
    } else if (healthy > 0) {
      title = "Update stopped partway";
      sentence = `${healthy} of ${plural(nodes.length, "machine")} ${healthy === 1 ? "is" : "are"} on ${version}. The rest are safely on their previous version. Approve the update again when you're ready.`;
    } else {
      title = "Update stopped. Nothing changed";
      sentence = "Your machines are still on their previous version. You can approve the update again.";
    }
  } else if (view === "awaiting" || view === "gesture") {
    pill = <span className="state-pill state-awaiting">Needs your passkey</span>;
    title = view === "awaiting" ? "Waiting for your passkey…" : "One more step";
    sentence = `Use your passkey to approve VegetableOS ${version} for ${listed(summary?.names ?? [])}.`;
    announce = `${title} ${sentence}`;
  } else if (view === "submitting" || view === "submitted") {
    pill = <span className="state-pill update-pill-busy">Updating</span>;
    title = "Checking your approval";
    sentence =
      view === "submitting" ? "Sending your approval to the hub." : "Each machine is checking your passkey.";
    announce = sentence;
  } else if (view === "cancelled") {
    title = "No changes made";
    sentence = "The passkey prompt was closed, so nothing was approved.";
    announce = `${title}. ${sentence}`;
  } else if (view === "unknown") {
    title = `Updating to ${version}`;
  } else if (plan.isPending) {
    title = "Checking machines…";
  } else if (current) {
    title = "Your garden is up to date";
    sentence =
      versions.length === 1
        ? `Every machine is on VegetableOS ${visibleText(versions[0] ?? "", true)}.`
        : `Every machine is up to date (versions ${versions.map((value) => visibleText(value, true)).join(", ")}).`;
  } else if (release) {
    title = `VegetableOS ${visibleText(release.version, true)} is ready`;
    const count = selected.length;
    sentence = !available.length
      ? "A few things need tending first."
      : count
        ? `${plural(count, "machine")} · about ${count * 2}–${count * 9} min${
            count > 1 && hubNode && selected.includes(hubNode) ? " · your hub goes last" : ""
          }`
        : "Choose at least one machine.";
  } else if (unchecked) {
    title = "Canopy could not check for updates";
    sentence =
      "Your machines could not fetch the list of releases. Check their internet connection, then check again.";
  } else if (rows.length) {
    // The title claims only what was checked. A machine that gave no answer may be behind, and
    // one that answered without a version is not known to be up to date.
    const silent = (row: UpdateRow) => /offline|unreachable/i.test(row.error ?? "");
    title = !rows.some((row) => row.result)
      ? "Canopy could not check for updates"
      : !rows.every((row) => row.error || upToDate(row))
        ? "Nothing to update right now"
        : rows.every((row) => !row.error || silent(row))
          ? "Every machine that answers is up to date"
          : "Some machines could not be checked";
  }

  const locked = view !== "idle";
  const stops = selectedRows.flatMap((row) => stopsOf(row).map((name) => visibleText(name, true)));
  const knownStops = selectedRows.every((row) => row.result?.preflight);
  const first = selectedRows[0];
  const again = () => {
    void progress.refetch();
    void plan.refetch();
  };
  const putAway = () => {
    if (key) dismiss(key);
    setFlow({ step: "idle" });
    void plan.refetch();
  };

  const planRows = (
    <ul className="update-machines">
      {rows.map((row) => {
        const name = visibleText(row.name || row.node, true);
        // A frosted machine says so once: its frozen workspaces are that same frost.
        const frosted = blockers(row).some((blocker) => blocker.code === "frost");
        const reasons = frosted ? [] : blockers(row).map((blocker) => blockerText(blocker, name));
        const result = row.result;
        const waiting = result?.progress.pending_health && result.progress.target?.version;
        const reasonId = `update-reason-${row.node}`;
        // The hub's own machine is not in that list; nothing is said where nothing is known.
        const model =
          Array.isArray(hardware.data) &&
          hardware.data.find((m) => `node-${m.fingerprint?.slice(0, 58)}` === row.node)?.model;
        return (
          <li className="update-machine" key={row.node} data-selected={selected.includes(row.node)}>
            {available.length > 1 && (
              // The label is the part a finger presses; the box inside it carries the name.
              <label className="update-pick">
                <input
                  type="checkbox"
                  aria-label={name}
                  aria-describedby={reasonId}
                  disabled={!available.includes(row.node) || locked}
                  checked={selected.includes(row.node)}
                  onChange={(event) =>
                    setSelected(
                      event.target.checked
                        ? [...selected, row.node]
                        : selected.filter((id) => id !== row.node),
                    )
                  }
                />
              </label>
            )}
            <VegIcon name={row.name} />
            <div className="update-identity">
              <strong>
                {name}
                {row.node === hubNode && <span className="state-pill state-hub">Hub</span>}
              </strong>
              {model && <p className="muted">{model}</p>}
            </div>
            <div className="update-state" id={reasonId}>
              {row.error ? (
                <p>
                  {/* "Update the others" is only said when another machine has an update. */}
                  {!release && /offline|unreachable/i.test(row.error)
                    ? `${name} is offline, so its version is not checked.`
                    : friendlyReason(row.error, name, "The machine said")}
                </p>
              ) : (
                result && (
                  <>
                    {selectableUpdate(row) || reasons.length ? (
                      <span className="num">
                        {visibleText(result.current_version, true)} →{" "}
                        {visibleText(result.target.version, true)}
                      </span>
                    ) : (
                      <>
                        <span className="num">{visibleText(result.current_version, true)}</span>
                        <span className="state-pill">
                          {result.reason && /older than|not newer/.test(updateStatus(result))
                            ? "Already newer"
                            : visibleText(updateStatus(result))}
                        </span>
                      </>
                    )}
                    {waiting && result.progress.state !== "restarting" && (
                      <p>
                        {stuck(row)
                          ? `${name} can only be updated again after a restart, which may start ${visibleText(waiting, true)}.`
                          : downloading(row)
                            ? `${visibleText(waiting, true)} is still downloading.`
                            : `${visibleText(waiting, true)} is downloaded and starts at the next restart.`}
                      </p>
                    )}
                    {frosted && (
                      <p>
                        {name} is frosted. <a href={`#machine-${encodeURIComponent(row.node)}`}>Thaw it</a>{" "}
                        before updating.
                      </p>
                    )}
                    {reasons.map((reason) => (
                      <p key={reason}>{reason}</p>
                    ))}
                    {result.progress.error && <p>The machine said: {visibleText(result.progress.error)}</p>}
                    {restartText(result).map((line) => (
                      <p key={line}>{line}</p>
                    ))}
                  </>
                )
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );

  const rolloutRows = (
    <ol className="update-machines update-rollout-machines">
      {nodes.map((node, index) => {
        const name = nameOf(node.node);
        const elapsed = clockText(hubNow - node.since);
        const isHub = node.node === rollout?.hub;
        const over = !running;
        // A step that was under way when the update stopped is not under way now.
        const states = stepStates(node, rollout?.state !== "consuming").map((state) =>
          over && state === "active" ? "pending" : state,
        );
        const line =
          node.phase === "healthy"
            ? `Healthy on ${version}`
            : node.phase === "rolled_back"
              ? `Went back to ${oldVersion(node.node)}. It's safe, and you can approve the update again.`
              : node.phase === "undone"
                ? `Downloaded update removed. Still on ${oldVersion(node.node)}.`
                : node.phase === "undo_failed"
                  ? "Still has the downloaded version. It may start at the next restart."
                  : node.phase === "failed"
                    ? "The update stopped here."
                    : over && node.phase === "restarting"
                      ? `Was restarting into ${version}. Check again to see whether it got there.`
                      : over
                        ? `Not updated. Still on ${oldVersion(node.node)}.`
                        : node.phase === "verifying"
                          ? "Checking your passkey"
                          : node.phase === "downloading"
                            ? `Downloading the update · ${elapsed}`
                            : node.phase === "restarting"
                              ? hubNow - node.since < 15
                                ? "Stopping workspaces, then restarting"
                                : `Waiting for it to come back · ${elapsed}`
                              : node.phase === "downloaded"
                                ? isHub
                                  ? "Ready to restart. Goes last"
                                  : "Ready to restart"
                                : isHub
                                  ? "Goes last"
                                  : "Waiting its turn";
        return (
          <li
            className="update-machine"
            key={node.node}
            data-phase={node.phase}
            data-active={running && states.includes("active")}
            style={{ "--i": index } as React.CSSProperties}
          >
            <VegIcon name={name} />
            <div className="update-identity">
              <strong>
                {name}
                {isHub && <span className="state-pill state-hub">Hub</span>}
              </strong>
              <p className="update-line">{line}</p>
              {node.reason && node.phase !== "healthy" && node.reason !== rollout?.failure?.reason && (
                <p className="update-line">{friendlyReason(node.reason, name, "The machine said")}</p>
              )}
            </div>
            <ol className="update-steps" aria-label={`${name} steps`}>
              {states.map((state, step) => {
                const labels = stepNames[step] ?? stepNames[0];
                const label = state === "done" ? labels[2] : state === "active" ? labels[1] : labels[0];
                return (
                  <li
                    className="update-step"
                    key={labels[0]}
                    data-state={state}
                    aria-current={state === "active" ? "step" : undefined}
                  >
                    <span className="update-step-mark" aria-hidden="true">
                      {state === "done" && <Check />}
                      {state === "active" && <span className="update-step-ring" />}
                      {state === "failed" && "!"}
                    </span>
                    <span className="update-step-label">{label}</span>
                    <span className="sr-only">
                      {state === "failed" ? " did not finish" : state === "pending" ? " not started" : ""}
                    </span>
                  </li>
                );
              })}
            </ol>
          </li>
        );
      })}
    </ol>
  );

  const meter = (
    <div className="update-progress">
      <div
        className="meter-track update-meter"
        role="progressbar"
        aria-label="Update progress"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? undefined}
        aria-valuetext={percent === null ? title : `${percent}%, ${announce || title}`}
        data-active={running || view === "submitting" || view === "submitted"}
        data-tone={view === "stopped" ? "stopped" : undefined}
        data-indeterminate={percent === null}
      >
        <span className="meter-fill" style={{ inlineSize: `${percent ?? 100}%` }} />
      </div>
      {percent !== null && <span className="update-percent num">{percent}%</span>}
    </div>
  );

  return (
    <section id="updates" aria-labelledby="updates-title">
      <div className="section-heading">
        <h2 id="updates-title">Updates</h2>
        <Button variant="outline" disabled={plan.isFetching || running} onClick={() => void plan.refetch()}>
          Check now
        </Button>
      </div>
      {plan.error && !running && <p role="alert">Updates unavailable. Try again when the hub returns.</p>}
      <div className="card update-flow" ref={card} data-state={view} aria-busy={running || undefined}>
        <header className="update-head">
          {view === "completed" && (
            <span className="update-done-mark" aria-hidden="true">
              <Check />
            </span>
          )}
          <div>
            <h3 ref={heading} tabIndex={-1}>
              {title}
            </h3>
            {sentence && (
              <p className="update-sentence" key={sentence.replace(/\d+ min left|\d+%/g, "")}>
                {sentence}
              </p>
            )}
          </div>
          {pill}
        </header>
        <p className="sr-only" role="status" aria-live="polite">
          {announce}
        </p>

        {(view === "running" ||
          view === "completed" ||
          view === "stopped" ||
          view === "submitting" ||
          view === "submitted") &&
          meter}

        {view === "running" && reconnecting && (
          <div className="update-reconnect">
            <strong>Your hub is restarting. Canopy will be right back.</strong>
            {hubAway > 720 ? (
              <>
                <p>
                  We can't reach your hub yet. It may still be starting. If it stays away, check the machine
                  itself.
                </p>
                <Button variant="outline" onClick={again}>
                  Try now
                </Button>
              </>
            ) : (
              <p>
                Keep this tab open. Usually 1–3 minutes
                {hubPhase ? ` · ${clockText(hubAway)}` : ""}
                {hubAway > 300 ? ". Taking longer than usual. Still trying." : ""}
              </p>
            )}
          </div>
        )}
        {view === "running" && !reconnecting && progress.isError && (
          <p className="update-line">Lost touch with the hub for a moment. Still trying.</p>
        )}

        {/* An interrupted update has no reason beyond the one the heading gives. */}
        {view === "stopped" && rollout?.state !== "interrupted" && (
          <div className="approval-notice update-notice" role="alert">
            {rollout?.failure ? (
              <p>
                {rollout.state === "consume_refused"
                  ? `${nameOf(rollout.failure.node)} didn't accept the approval, so nothing was changed. `
                  : ""}
                {friendlyReason(rollout.failure.reason, nameOf(rollout.failure.node), "The machine said")}
              </p>
            ) : (
              rollout?.error && <p>{friendlyReason(rollout.error)}</p>
            )}
            {rollout?.undo_failures?.map((failure) => (
              <p key={failure}>{visibleText(failure)}</p>
            ))}
            {!rollout?.failure && !rollout?.error && !rollout?.undo_failures?.length && <p>{sentence}</p>}
          </div>
        )}

        {(view === "running" || view === "completed" || view === "stopped") && nodes.length > 0
          ? rolloutRows
          : // Up to date, or unchecked for one shared reason: the heading has said it all.
            view !== "unknown" &&
            view !== "submitted" &&
            view !== "submitting" &&
            !(view === "idle" && (current || unchecked)) &&
            planRows}

        {view === "idle" && available.length > 0 && selected.length > 0 && (
          <div className="update-consequences">
            <h4>Before you update</h4>
            <ul>
              <li>
                {selected.length > 1
                  ? "Each machine restarts once, one at a time. Your hub goes last."
                  : `${first ? nameOf(first.node) : "The machine"} restarts once.`}
              </li>
              <li>
                {stops.length > 0
                  ? `${plural(stops.length, "running workspace")} will stop and start again after the restart: ${stops.join(", ")}.`
                  : knownStops
                    ? "No workspaces are running, so nothing will be interrupted."
                    : "Running workspaces on these machines will stop and start again after the restart."}
              </li>
              {hubNode && selected.includes(hubNode) && (
                <li>Canopy goes offline for 1–3 minutes while the hub restarts, then comes back.</li>
              )}
            </ul>
            {release && (
              <details>
                <summary>Technical details</summary>
                <dl>
                  <dt>Release</dt>
                  <dd>{visibleText(release.version, true)}</dd>
                  <dt>Image digest</dt>
                  <dd>
                    <code className="update-digest">{visibleText(release.image_digest ?? "", true)}</code>
                  </dd>
                  {release.manifest_digest && (
                    <>
                      <dt>Manifest digest</dt>
                      <dd>
                        <code className="update-digest">{visibleText(release.manifest_digest, true)}</code>
                      </dd>
                    </>
                  )}
                </dl>
              </details>
            )}
          </div>
        )}

        {(view === "awaiting" || view === "gesture") && summary && (
          <div className="update-consequences">
            <h4>You're approving</h4>
            <ul>
              <li>
                VegetableOS {version} on {listed(summary.names)}
              </li>
              <li>
                {summary.stops > 0
                  ? `${plural(summary.stops, "running workspace")} will stop and start again after the restart.`
                  : "Each machine restarts once, one at a time."}
              </li>
            </ul>
            {"pending" in flow && (
              <code className="update-digest">
                {visibleText(flow.pending.operation.parameters.image_digest ?? "", true)}
              </code>
            )}
          </div>
        )}

        {view === "unknown" && (
          <div className="approval-notice approval-notice-unknown update-notice" role="alert">
            <h4>Result unconfirmed</h4>
            <p>
              You signed this update. The hub may have started it even though Canopy received no confirmation.
            </p>
            <p>Canopy is watching for progress. Check your machines before starting another update.</p>
          </div>
        )}
        {view === "refused" && flow.step === "refused" && (
          <div className="approval-notice update-notice" role="alert">
            <p>{flow.message}</p>
          </div>
        )}
        {view === "idle" && progress.data?.pending && (
          <p className="update-line">
            An update is waiting for your passkey. <a href="/settings/approvals">Review it in Approvals →</a>
          </p>
        )}

        <footer className="update-actions">
          {view === "idle" && available.length > 0 && (
            <Button disabled={selected.length === 0} onClick={() => void start()}>
              {selected.length === 1 && first
                ? `Update ${nameOf(first.node)}`
                : `Update ${plural(selected.length, "machine")}`}
            </Button>
          )}
          {view === "preparing" && <Button disabled>Preparing…</Button>}
          {view === "awaiting" && (
            <p className="update-waiting">
              <span className="passkey-wait" aria-hidden="true" />
              Follow your device's passkey prompt.
            </p>
          )}
          {view === "gesture" && flow.step === "gesture" && (
            <>
              <Button onClick={() => void sign(flow.pending, false)}>Approve with passkey</Button>
              <Button
                variant="outline"
                onClick={() => {
                  void forget(flow.pending);
                  setFlow({ step: "idle" });
                }}
              >
                Not now
              </Button>
            </>
          )}
          {(view === "cancelled" || view === "refused") && (
            <>
              <Button ref={retry} disabled={selected.length === 0} onClick={() => void start()}>
                Try again
              </Button>
              <Button variant="outline" onClick={() => setFlow({ step: "idle" })}>
                Not now
              </Button>
            </>
          )}
          {view === "unknown" && (
            <>
              <Button onClick={again}>Check now</Button>
              <Button variant="outline" onClick={() => setFlow({ step: "idle" })}>
                Back to updates
              </Button>
            </>
          )}
          {view === "completed" && (
            <>
              <p className="update-line">
                {summary?.stops
                  ? `${plural(summary.stops, "workspace")} ${summary.stops === 1 ? "was" : "were"} stopped for the restart and ${summary.stops === 1 ? "starts" : "start"} again on ${summary.stops === 1 ? "its" : "their"} own. Any that can't start are listed under Updates.`
                  : "Workspaces that were running start again on their own. Any that can't start are listed under Updates."}
              </p>
              <Button asChild variant="outline">
                <a href="/workspaces">Open workspaces</a>
              </Button>
              <Button onClick={putAway}>Done</Button>
            </>
          )}
          {view === "stopped" && <Button onClick={putAway}>Check again</Button>}
          {view === "idle" && release && (
            <a
              href={`https://github.com/ItsVej/VegetableOS/releases/tag/${encodeURIComponent(release.version)}`}
              target="_blank"
              rel="noreferrer"
            >
              Release notes ↗
            </a>
          )}
        </footer>
        {view === "idle" && available.length > 0 && (
          <p className="update-note">
            You'll be asked for your passkey right away. One touch covers every selected machine, and each
            machine checks it itself.
          </p>
        )}
        {view === "running" && !reconnecting && (
          <p className="update-note">You can leave this page. The update keeps going.</p>
        )}
      </div>
    </section>
  );
}

export function updateStatus(result: NonNullable<UpdateRow["result"]>) {
  const states: Record<string, string> = {
    consumed: "Approval accepted",
    stage_undone: "Unstaged approval cleared",
    rollback_requested: "Rollback requested",
    undo_failed: "Downloaded update kept",
    staged: "Staged",
    restarting: "Restarting",
    healthy: "Healthy",
    rolled_back: "Rolled back",
    failed: "Failed",
  };
  if (
    !result.available &&
    result.reason &&
    result.reason !== "already installed" &&
    ["available", "healthy"].includes(result.progress.state)
  ) {
    return result.reason;
  }
  return (
    states[result.progress.state] ??
    (result.available ? `Update available ${result.target.version}` : "Up to date")
  );
}
