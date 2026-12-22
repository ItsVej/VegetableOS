import { useQueries, useQuery } from "@tanstack/react-query";
import { type ReactNode, type Ref, useEffect, useId, useRef, useState } from "react";
import { api, request } from "@/lib/api";
import { visibleText } from "@/lib/approval";
import { spaced } from "@/lib/utils";
import { hubStale, useHubLink } from "@/lib/hub-link";
import { startWorkQuery, useMachines } from "@/lib/machines";
import { ago, span, useNow } from "@/lib/age";
import { Gauge, staleReadingsAt } from "./machine-metrics";
import { MachineRecovery } from "./machine-recovery";
import { MachineRemove } from "./machine-remove";
import { MachineReturn } from "./machine-return";
import { Icon } from "./shell";
import { StartWork } from "./start-work";
import { Button } from "./ui/button";
import { type Machine, VegIcon } from "./vegetables";
import { ActionMessages, useWorkspaceAction, WorkspaceAction } from "./workspace-action";
import { StatusPill, shownState } from "./workspace-status";

const machineState = (state: string) => (state.toLowerCase() === "ready" ? "Online" : state);
const stateClass = (state?: string) => {
  if (!state) return "";
  const s = state.toLowerCase();
  if (s === "ready" || s === "online") return "state-online";
  if (s === "offline") return "state-offline";
  if (s === "awaiting approval" || s === "discovered") return "state-awaiting";
  return `state-${s.replace(/\s+/g, "-")}`;
};

export function Nodes({ welcome }: { welcome?: ReactNode }) {
  const [selected, setSelected] = useState<string>(() =>
    typeof window !== "undefined" && location.hash.startsWith("#machine-")
      ? decodeURIComponent(location.hash.slice(9))
      : "",
  );
  const drawer = useRef<HTMLElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const close = () => {
    setSelected("");
    opener.current?.focus();
  };
  useEffect(() => {
    if (!selected) return;
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    drawer.current?.focus();
  }, [selected]);
  const now = useNow();
  const nodes = useMachines();
  const hardware = useQuery({
    queryKey: ["adoption"],
    queryFn: () => request("GET", "/owner/adoption") as Promise<{ fingerprint: string; model: string }[]>,
    retry: false,
  });
  const hardwareName = (n: Machine) =>
    n.model ||
    (Array.isArray(hardware.data)
      ? hardware.data.find((m) => `node-${m.fingerprint?.slice(0, 58)}` === n.node)?.model
      : undefined);
  return (
    <section id="nodes" aria-labelledby="nodes-title">
      <h2 id="nodes-title" className="sr-only">
        Machines
      </h2>
      {nodes.isPending && <p role="status">Checking on your machines…</p>}
      {nodes.error && !nodes.data && (
        <p role="alert">Machines unavailable. Try again when the hub returns.</p>
      )}
      {nodes.data?.length === 0 && <p>No machines here yet. Add one below to begin.</p>}
      <div>
        <div className="fleet-overview">
          <ul className="node-grid">
            {nodes.data?.map((n) => (
              <li key={n.node} className="machine-card" data-selected={selected === n.node || undefined}>
                <div className="machine-card-head">
                  <VegIcon name={n.name} />
                  <div className="machine-card-title">
                    <div className="name-line">
                      <h3 id={`machine-name-${n.node}`}>{n.name || "Unnamed machine"}</h3>
                      {n.role === "hub" && <span className="state-pill state-hub">Hub</span>}
                    </div>
                    {hardwareName(n) && <p className="machine-hardware">{hardwareName(n)}</p>}
                  </div>
                  <MachineStatePill machine={n} />
                </div>
                {n.state === "Offline" ? (
                  // A machine that is not reporting has no current readings to show.
                  <p className="machine-quiet">{lastReport(n, now)}</p>
                ) : (
                  <MachineMeters node={n.node} onAlert={() => setSelected(n.node)} />
                )}
                <div className="machine-card-foot">
                  {n.state !== "Offline" && <MachineCounts node={n.node} />}
                  <button
                    type="button"
                    className="card-open"
                    aria-expanded={selected === n.node}
                    // Three buttons with one name tell a screen reader nothing: each says whose it is.
                    aria-describedby={`machine-name-${n.node}`}
                    onClick={() => setSelected(selected === n.node ? "" : n.node)}
                  >
                    View machine <span aria-hidden="true">→</span>
                  </button>
                </div>
              </li>
            ))}
          </ul>
          {welcome}
        </div>
        {selected && <div className="drawer-scrim" aria-hidden="true" onClick={close} />}
        {selected && (
          <aside
            className="machine-drawer"
            ref={drawer}
            tabIndex={-1}
            aria-label="Machine details"
            onKeyDown={(e) => {
              if (e.key === "Escape") close();
              if (e.key === "Tab" && matchMedia("(max-width: 640px)").matches) {
                const controls = Array.from(
                  e.currentTarget.querySelectorAll<HTMLElement>("button, a, select, summary"),
                );
                const first = controls[0],
                  last = controls.at(-1);
                if (
                  e.shiftKey &&
                  (document.activeElement === first || document.activeElement === drawer.current)
                ) {
                  e.preventDefault();
                  last?.focus();
                } else if (!e.shiftKey && document.activeElement === last) {
                  e.preventDefault();
                  first?.focus();
                }
              }
            }}
          >
            <div className="sheet-handle" />
            {(() => {
              const sel = Array.isArray(nodes.data) ? nodes.data.find((n) => n.node === selected) : undefined;
              return (
                <>
                  <div className="drawer-head">
                    <div className="drawer-icon-wrap">
                      <VegIcon name={sel?.name ?? ""} />
                    </div>
                    <div className="drawer-title-col">
                      <div className="name-line">
                        <h2>{sel?.name ?? "Machine"}</h2>
                        {sel?.role === "hub" && <span className="state-pill state-hub">Hub</span>}
                      </div>
                      <div className="drawer-status-meta">
                        {sel && <MachineStatePill machine={sel} />}
                        {sel && sel.role !== "hub" && (
                          <span className="muted seen-stamp">{lastReport(sel, now)}</span>
                        )}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="drawer-close"
                      aria-label="Close machine details"
                      onClick={close}
                    >
                      <Icon name="close" />
                    </button>
                  </div>
                  <MachineReturn key={selected + "-return"} machine={sel} />
                  {sel?.state === "Awaiting approval" && (
                    <div className="drawer-approval-notice">
                      <div className="notice-body">
                        <strong>Awaiting Passkey Approval</strong>
                        <p>
                          This machine booted from installer media and is waiting for your signature before it
                          can join your garden.
                        </p>
                        <button type="button" className="notice-action" onClick={close}>
                          Review &amp; approve machine ↓
                        </button>
                      </div>
                    </div>
                  )}
                </>
              );
            })()}
            <Workspaces key={selected} node={selected} />
            <MachineWork node={selected} />
            <MachineHealthDetails node={selected} />
            <MachineRecovery
              key={selected + "-recovery"}
              node={selected}
              name={nodes.data?.find((n) => n.node === selected)?.name ?? selected}
            />
            <MachineRemove
              key={selected + "-remove"}
              machine={nodes.data?.find((n) => n.node === selected)}
            />
          </aside>
        )}
      </div>
    </section>
  );
}
/** When a machine last reported to the hub, in words. */
function lastReport(machine: Machine, now: number) {
  return machine.last_seen ? `Last report ${ago(machine.last_seen * 1000, now)}` : "Has not reported yet";
}
function useTasks() {
  return useQuery({
    queryKey: ["tasks"],
    queryFn: () =>
      request("GET", "/owner/tasks") as Promise<
        { node: string; items: { name?: string; state?: string }[] }[]
      >,
    retry: false,
  });
}
function MachineWork({ node }: { node: string }) {
  const tasks = useTasks();
  const items = Array.isArray(tasks.data) ? (tasks.data.find((n) => n.node === node)?.items ?? []) : [];
  return (
    <section className="machine-work">
      {items.length > 0 && (
        <>
          <h3>Tasks</h3>
          <ul>
            {items.map((t) => (
              <li key={`${t.name}-${t.state}`}>
                {t.name} · {t.state}
              </li>
            ))}
          </ul>
        </>
      )}
      <a href="/workspaces">Manage workspaces →</a>
    </section>
  );
}
function MachineMeters({ node, onAlert }: { node: string; onAlert: () => void }) {
  const metrics = useQuery({
    queryKey: ["metrics", node],
    queryFn: () =>
      request("GET", `/owner/nodes/${encodeURIComponent(node)}/metrics`) as Promise<{
        points: { observed_at: number; metrics: Record<string, number> }[];
        workspaces: string[];
        alerts?: { id: number }[];
        active_alerts?: { id: number; rule: string }[];
      }>,
    retry: false,
    refetchInterval: 60000,
  });
  useEffect(() => {
    if (metrics.data?.alerts?.some((a) => location.hash === `#alert-${a.id}`)) onAlert();
  }, [metrics.data, onAlert]);
  const workspaces = useQuery(startWorkQuery(node));
  const now = useNow();
  const points = metrics.data?.points ?? [];
  const staleAt = staleReadingsAt(points, now);
  const hasPool = points.some((p) => Number.isFinite(p.metrics.pool_data_percent));
  const whole =
    workspaces.data?.whole_machine ?? workspaces.data?.workspaces?.find((w) => w.whole_machine)?.name;
  return (
    <div className="machine-meters">
      {staleAt !== undefined ? (
        <p className="machine-quiet">No readings for {span(now - staleAt * 1000)}</p>
      ) : (
        <div className="metrics-bars">
          <Gauge name="cpu_percent" points={points} />
          <Gauge name="memory_percent" points={points} />
          {hasPool || !points.length ? (
            <Gauge name="pool_data_percent" points={points} />
          ) : (
            // A machine too small for a workspace pool reports no pool figure at all.
            <p className="metric-unavailable">No room for workspaces on this machine</p>
          )}
        </div>
      )}
      {Boolean(metrics.data?.active_alerts?.length) && (
        <button type="button" className="alert-badge-btn" onClick={onAlert}>
          Needs attention
        </button>
      )}
      {staleAt === undefined && points.some((p) => Number.isFinite(p.metrics.battery_percent)) && (
        <Gauge name="battery_percent" points={points} />
      )}
      {whole && <p className="whole-machine-tag">{whole} uses the whole machine</p>}
    </div>
  );
}

/** A machine's state in a word. Frosted outranks Online: its agents are stopped. */
function MachineStatePill({ machine }: { machine: Machine }) {
  const listing = useQuery(startWorkQuery(machine.node));
  if (listing.data?.frozen && machine.state !== "Offline")
    return <span className="state-pill state-frost">Frosted</span>;
  return (
    <span className={`state-pill ${stateClass(machine.state)}`}>
      <span className="state-dot" aria-hidden="true" />
      {machineState(machine.state)}
    </span>
  );
}

/** What is on a machine, in a few words, at the foot of its card. */
function MachineCounts({ node }: { node: string }) {
  const tasks = useTasks();
  const paused = useQuery({
    queryKey: ["paused-tasks", node],
    queryFn: () => api.get("/owner/nodes/{node}/paused-tasks", node),
    retry: false,
    refetchInterval: 30000,
  });
  const workspaces = useQuery(startWorkQuery(node));
  const count = Array.isArray(workspaces.data?.workspaces) ? workspaces.data.workspaces.length : undefined;
  const taskCount = Array.isArray(tasks.data)
    ? tasks.data.find((n) => n.node === node)?.items?.length
    : undefined;
  return (
    <p className="machine-counts">
      {count !== undefined && (
        <span>
          {count} {count === 1 ? "workspace" : "workspaces"}
        </span>
      )}
      {taskCount !== undefined && (
        <span>
          {taskCount} {taskCount === 1 ? "task" : "tasks"}
        </span>
      )}
      {Array.isArray(paused.data) && paused.data.length > 0 && (
        <span className="paused">{paused.data.length} paused</span>
      )}
    </p>
  );
}

export function Workspaces({
  node,
  machine,
  headingLevel = 3,
  newWorkspace = false,
  createOpen = false,
  firstRun = false,
  onCreate,
  onCloseCreate,
}: {
  node: string;
  machine?: string;
  headingLevel?: 2 | 3;
  newWorkspace?: boolean;
  createOpen?: boolean;
  /** Nothing has been created anywhere yet: the empty state leads through the first steps. */
  firstRun?: boolean;
  onCreate?: () => void;
  onCloseCreate?: () => void;
}) {
  const machines = useMachines();
  const isHub = machines.data?.some((m) => m.node === node && m.role === "hub") === true;
  const headingId = useId();
  const noticeId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const machineName = machine ?? node;
  const Heading = headingLevel === 2 ? "h2" : "h3";
  const WorkspaceHeading = headingLevel === 2 ? "h3" : "h4";
  const status = useQuery(startWorkQuery(node));
  const data = status.data;
  const pilots = data?.windows_pilots ?? [];
  const doing = (name: string) => data?.operations?.find((operation) => operation.workspace === name)?.action;
  const wholeMachine = data?.whole_machine || null;
  const machineInfo = machines.data?.find((m) => m.node === node);
  const offline = machineInfo?.state === "Offline";
  const now = useNow();
  // The last listing is kept when a refresh fails; it is then history and must say so. When the
  // hub itself is silent the banner already says it for every machine at once.
  const hubSilent = hubStale(useHubLink());
  const lastKnown = status.isError && Array.isArray(data?.workspaces);
  const machineMeta = machineInfo?.model;
  // While the first-run guide offers "New workspace" as its next step, the header leaves it to the guide.
  const guided = data?.chatgpt?.state === "done";
  const guideOffers = firstRun && guided && data?.workspaces?.length === 0 && !data.windows_pilots?.length;
  // Closing the form returns focus to whichever button opened it.
  const wasOpen = useRef(createOpen);
  useEffect(() => {
    if (wasOpen.current && !createOpen) triggerRef.current?.focus();
    wasOpen.current = createOpen;
  }, [createOpen]);
  const header = newWorkspace ? (
    <div className="machine-work-head">
      <VegIcon name={machineName} />
      <Heading id={headingId}>{machine ?? "Workspaces"}</Heading>
      {isHub && <span className="state-pill state-hub">Hub</span>}
      {/* Said beside the name, where a phone shows it too. A healthy machine says nothing. */}
      {offline && <span className="state-pill state-offline">Offline</span>}
      {data?.frozen && !offline && <span className="state-pill state-frost">Frosted</span>}
      {machineMeta && <span className="machine-head-meta">{machineMeta}</span>}
      <Button
        hidden={guideOffers}
        ref={guideOffers ? undefined : triggerRef}
        type="button"
        variant="outline"
        size="xs"
        aria-expanded={createOpen}
        aria-controls={`create-${node}`}
        aria-label={`New workspace on ${machineName}`}
        aria-disabled={wholeMachine || offline ? true : undefined}
        aria-describedby={wholeMachine ? noticeId : undefined}
        disabled={Boolean(wholeMachine) || offline}
        title={offline ? `${machineName} is offline` : undefined}
        onClick={() => {
          if (wholeMachine || offline) return;
          onCreate?.();
        }}
      >
        <Icon name="plus" />
        New workspace
      </Button>
    </div>
  ) : (
    <Heading id={headingId}>{machine ?? "Workspaces"}</Heading>
  );
  return (
    <section className="machine-work workspace-list" aria-labelledby={headingId} key={node}>
      {header}
      {wholeMachine && (
        <p className="machine-note" id={noticeId}>
          {visibleText(wholeMachine, true)} uses the whole machine.
        </p>
      )}
      {createOpen && (
        <div className="drawer-scrim create-scrim" aria-hidden="true" onClick={() => onCloseCreate?.()} />
      )}
      {createOpen && (
        <StartWork
          machine={isHub ? { node, name: machineName, role: "hub" } : { node, name: machineName }}
          open
          onClose={() => onCloseCreate?.()}
        />
      )}
      {data?.frozen && !offline && newWorkspace && (
        <p className="machine-note">
          Every agent on this machine is stopped.{" "}
          <a href={`/machines#machine-${encodeURIComponent(node)}`}>Thaw {machineName}</a>
        </p>
      )}
      {status.isPending && <p role="status">Checking workspaces…</p>}
      {hubSilent && lastKnown ? null : lastKnown ? (
        <p role="status" className="stale-note">
          {machineName} stopped answering {ago(status.dataUpdatedAt, now)}. These are its last known
          workspaces.
        </p>
      ) : (
        (status.error || (data && !Array.isArray(data.workspaces))) &&
        (offline ? (
          <p role="alert" className="machine-note">
            {machineName} is offline. {lastReport(machineInfo, now)}.
          </p>
        ) : (
          <p role="alert">Workspace listing unavailable. Try again when this machine returns.</p>
        ))
      )}
      {Array.isArray(data?.workspaces) &&
        (data.workspaces.length || pilots.length ? (
          <ul className="workspace-cards" data-stale={lastKnown || undefined}>
            {data.workspaces.map((workspace) => (
              <li key={workspace.name} className="workspace-card" data-state={workspace.state}>
                <div className="workspace-card-head">
                  <WorkspaceHeading>
                    <a
                      href={`/workspaces/${encodeURIComponent(node)}/${encodeURIComponent(workspace.name)}/setup`}
                    >
                      {visibleText(workspace.name, true)}
                    </a>
                  </WorkspaceHeading>
                  <WorkingPill
                    state={shownState(workspace.state, data.frozen) ?? workspace.state}
                    doing={doing(workspace.name)}
                  />
                </div>
                <p className="workspace-card-meta">
                  {workspace.cpus && <span>{workspace.cpus} vCPU</span>}
                  {workspace.memory && <span>{spaced(workspace.memory)} RAM</span>}
                  <span>{workspace.size ? `${spaced(workspace.size)} disk` : "Disk size unavailable"}</span>
                  {workspace.whole_machine && <span className="tag">Whole machine</span>}
                  {workspace.delete_blocked_reason && <span className="tag warn">Incomplete</span>}
                </p>
                <div className="workspace-card-foot">
                  <WorkspaceCardFoot
                    node={node}
                    name={workspace.name}
                    stopped={workspace.state === "Stopped"}
                  />
                </div>
              </li>
            ))}
            {pilots.map((pilot) => (
              <li key={`windows-pilot-${pilot.name}`} className="workspace-card" data-state={pilot.state}>
                <div className="workspace-card-head">
                  <WorkspaceHeading>
                    <a
                      href={`/workspaces/${encodeURIComponent(node)}/${encodeURIComponent(pilot.name)}/setup?kind=windows`}
                    >
                      {visibleText(pilot.name, true)}
                    </a>
                  </WorkspaceHeading>
                  <WorkingPill state={pilot.state} doing={doing(pilot.name)} />
                </div>
                <p className="workspace-card-meta">
                  <span className="tag">Windows pilot</span>
                  {pilot.cpus && <span>{pilot.cpus} vCPU</span>}
                  {pilot.memory && <span>{spaced(pilot.memory)} RAM</span>}
                </p>
                <div className="workspace-card-foot">
                  <WorkspaceAction node={node} name={pilot.name} state={pilot.state} kind="windows" />
                </div>
              </li>
            ))}
          </ul>
        ) : createOpen ? null : firstRun ? (
          <FirstSteps connected={guided} onCreate={() => onCreate?.()} createRef={triggerRef} />
        ) : (
          // The button beside the machine's name is the one way in; this only says why it is empty.
          <p className="workspace-empty">No workspaces on this machine yet.</p>
        ))}
    </section>
  );
}

/**
 * The first run, from an empty garden to a working agent. It stands where the first workspace
 * will be, and gives way to it: the workspace's own page carries on from there.
 */
function FirstSteps({
  connected,
  onCreate,
  createRef,
}: {
  connected: boolean;
  onCreate: () => void;
  createRef: Ref<HTMLButtonElement>;
}) {
  const headingId = useId();
  return (
    <section className="first-steps" aria-labelledby={headingId}>
      <h3 id={headingId}>Three steps to your first agent</h3>
      <ol className="steps">
        <li data-step={connected ? "done" : "active"} aria-current={connected ? undefined : "step"}>
          <span className="step-number" aria-hidden="true">
            1
          </span>
          <div className="step-body">
            <h4>Connect a model account</h4>
            {!connected && (
              <>
                <p>Agents run on a subscription you already have. The sign-in stays on your hub.</p>
                <a className="button-primary" href="/models">
                  Connect an account
                </a>
              </>
            )}
          </div>
        </li>
        <li data-step={connected ? "active" : undefined} aria-current={connected ? "step" : undefined}>
          <span className="step-number" aria-hidden="true">
            2
          </span>
          <div className="step-body">
            <h4>Create a workspace</h4>
            <p>A private computer for one project, on this machine.</p>
            {connected && (
              <Button ref={createRef} type="button" onClick={onCreate}>
                New workspace
              </Button>
            )}
          </div>
        </li>
        <li>
          <span className="step-number" aria-hidden="true">
            3
          </span>
          <div className="step-body">
            <h4>Open it in T3 Code</h4>
            <p>The workspace’s page shows how, on your computer or your phone.</p>
          </div>
        </li>
      </ol>
    </section>
  );
}

/** A workspace's state, or what its machine is doing to it right now. */
function WorkingPill({ state, doing }: { state: string; doing?: "start" | "stop" | undefined }) {
  return <StatusPill state={state} busy={!!doing} busyLabel={doing === "stop" ? "Stopping…" : "Starting…"} />;
}

/**
 * One thing to do with a card: start a stopped workspace, open any other. What the start did is
 * said here whichever of the two is showing, so it is still announced once the button has gone.
 */
function WorkspaceCardFoot({ node, name, stopped }: { node: string; name: string; stopped: boolean }) {
  const action = useWorkspaceAction(node, name, "Stopped");
  const held = useRef(false);
  const open = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    // The button the keyboard was on has gone: carry on from the workspace's own link.
    if (!stopped && held.current) open.current?.closest("li")?.querySelector("a")?.focus();
    held.current = false;
  }, [stopped]);
  return (
    <>
      {stopped ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label={action.accessibleLabel}
          aria-busy={action.busy}
          disabled={action.busy}
          onClick={(e) => {
            e.stopPropagation();
            held.current = true;
            void action.run();
          }}
        >
          {action.label}
        </Button>
      ) : (
        <span ref={open} className="workspace-card-open" aria-hidden="true">
          Open
          <Icon name="arrow-right" />
        </span>
      )}
      <ActionMessages message={action.message} failed={action.failed} />
    </>
  );
}

function MachineHealthDetails({ node }: { node: string }) {
  const query = useQuery({
    queryKey: ["metrics", node],
    queryFn: () =>
      request("GET", `/owner/nodes/${encodeURIComponent(node)}/metrics`) as Promise<{
        active_alerts?: { id: number; rule: string }[];
      }>,
    retry: false,
  });
  const active = query.data?.active_alerts ?? [];
  return (
    <section>
      <h3>Needs attention</h3>
      {query.isError ? (
        <p>Health details unavailable. Try again when the machine returns.</p>
      ) : !query.data ? (
        <p role="status">Checking this machine…</p>
      ) : active.length ? (
        <ul>
          {active.map((a) => (
            <li key={`${a.id}-${a.rule}`}>
              {a.rule.includes("offline")
                ? "This machine is offline."
                : a.rule.includes("pool") || a.rule.includes("disk")
                  ? "Disk space needs attention."
                  : a.rule.includes("memory")
                    ? "Memory is under pressure."
                    : a.rule.includes("cpu")
                      ? "CPU is busy."
                      : "Check this machine and its paused work."}
            </li>
          ))}
        </ul>
      ) : (
        <p>No issues reported.</p>
      )}
    </section>
  );
}
