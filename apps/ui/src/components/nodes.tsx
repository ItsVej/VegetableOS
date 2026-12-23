import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, type Ref, useEffect, useId, useRef, useState } from "react";
import { api, request } from "@/lib/api";
import { visibleText } from "@/lib/approval";
import { spaced } from "@/lib/utils";
import { hubStale, useHubLink } from "@/lib/hub-link";
import {
  adoptionQuery,
  keptIn,
  modelsQuery,
  setRefusedCreate,
  startWorkQuery,
  useMachines,
  useRefusedCreate,
  useSent,
  waitingOn,
} from "@/lib/machines";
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
  // A link on this page to a machine's sheet changes only the hash, and not even that when the
  // sheet it names was closed a moment ago.
  useEffect(() => {
    const follow = () => {
      if (location.hash.startsWith("#machine-")) setSelected(decodeURIComponent(location.hash.slice(9)));
    };
    const again = (event: MouseEvent) => {
      const link = event.target instanceof Element ? event.target.closest("a") : null;
      if (link?.getAttribute("href") === location.hash) follow();
    };
    addEventListener("hashchange", follow);
    document.addEventListener("click", again);
    return () => {
      removeEventListener("hashchange", follow);
      document.removeEventListener("click", again);
    };
  }, []);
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
  const hardware = useQuery(adoptionQuery);
  const hardwareName = (n: Machine) => hardwareOf(hardware.data, n.node)?.model;
  const pc = (n: Machine | undefined) => keptIn(hardwareOf(hardware.data, n?.node));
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
                <MachineMeters
                  node={n.node}
                  // A machine that is not reporting has no current readings to show.
                  quiet={
                    n.state === "Offline" ? (
                      <>
                        {lastReport(n, now)}
                        <Wake pc={pc(n)} />
                      </>
                    ) : undefined
                  }
                  onAlert={() => setSelected(n.node)}
                />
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
                    View machine
                    <Icon name="arrow-right" />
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
                        {sel && sel.role !== "hub" && sel.state !== "Offline" && (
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
                </>
              );
            })()}
            <Workspaces key={selected} node={selected} />
            <p className="machine-work">
              <a href="/workspaces">
                Manage workspaces
                <Icon name="arrow-right" />
              </a>
            </p>
            {/* Health and thaw are asked of the machine itself: an offline one cannot answer. */}
            {nodes.data?.find((n) => n.node === selected)?.state !== "Offline" && (
              <>
                <MachineHealthDetails node={selected} />
                <MachineRecovery
                  key={selected + "-recovery"}
                  node={selected}
                  name={nodes.data?.find((n) => n.node === selected)?.name ?? selected}
                />
              </>
            )}
            <MachineRemove
              key={selected + "-remove"}
              machine={nodes.data?.find((n) => n.node === selected)}
              pc={pc(nodes.data?.find((n) => n.node === selected))}
            />
          </aside>
        )}
      </div>
    </section>
  );
}
type Hardware = { fingerprint: string; model: string; disk_serial: string };
const hardwareOf = (rows: Hardware[] | undefined, node: string | undefined) =>
  Array.isArray(rows) ? rows.find((m) => `node-${m.fingerprint?.slice(0, 58)}` === node) : undefined;
/** A machine inside a PC its owner keeps using is offline whenever that PC sleeps: say which one to wake. */
function Wake({ pc }: { pc: string | undefined }) {
  if (!pc) return null;
  return (
    <>
      . Runs inside {pc}. Wake that PC. Still offline? Run <code>veg machine status {pc}</code>.
    </>
  );
}
/** An offline machine, said the same way wherever its workspaces would have been. */
export function OfflineNote({ machine, name }: { machine: Machine; name: string }) {
  const now = useNow();
  const pc = keptIn(hardwareOf(useQuery(adoptionQuery).data, machine.node));
  return (
    <p role="alert" className="machine-note">
      {name} is offline. {lastReport(machine, now)}
      {pc ? <Wake pc={pc} /> : ". Check that it is switched on and connected."} Its workspaces are on its disk
      and come back with it.
    </p>
  );
}
/** When a machine last reported to the hub, in words. */
function lastReport(machine: Machine, now: number) {
  return machine.last_seen ? `Last report ${ago(machine.last_seen * 1000, now)}` : "Has not reported yet";
}
/** What an alert means, in the fewest words that tell the owner where to look. */
function alertReason(rule: string) {
  if (rule.includes("offline")) return "Offline";
  if (rule.includes("pool") || rule.includes("disk")) return "Disk almost full";
  if (rule.includes("memory")) return "Memory under pressure";
  if (rule === "battery_low") return "Battery low";
  if (rule === "on_battery") return "On battery";
  if (rule === "snapshots_stale") return "Checkpoints are out of date";
  if (rule === "stuck_vm") return "A workspace is stuck";
  return "Needs attention";
}
function MachineMeters({ node, quiet, onAlert }: { node: string; quiet: ReactNode; onAlert: () => void }) {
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
  // A notification links to its alert. Open that machine once, then let the address name the
  // machine instead: closing the sheet stays closed, and a reload still finds it.
  const open = useRef(onAlert);
  open.current = onAlert;
  useEffect(() => {
    if (!metrics.data?.alerts?.some((a) => location.hash === `#alert-${a.id}`)) return;
    open.current();
    history.replaceState(history.state, "", `#machine-${encodeURIComponent(node)}`);
  }, [metrics.data, node]);
  const workspaces = useQuery(startWorkQuery(node));
  const now = useNow();
  const points = metrics.data?.points ?? [];
  const staleAt = staleReadingsAt(points, now);
  const hasPool = points.some((p) => Number.isFinite(p.metrics.pool_data_percent));
  const whole =
    workspaces.data?.whole_machine ?? workspaces.data?.workspaces?.find((w) => w.whole_machine)?.name;
  if (quiet) return <p className="machine-quiet">{quiet}</p>;
  const active = metrics.data?.active_alerts ?? [];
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
      {active[0] && (
        <button type="button" className="alert-badge-btn" onClick={onAlert}>
          {alertReason(active[0].rule)}
          {active.length > 1 && ` and ${active.length - 1} more`}
        </button>
      )}
      {staleAt === undefined && points.some((p) => Number.isFinite(p.metrics.battery_percent)) && (
        <Gauge name="battery_percent" points={points} />
      )}
      {whole && <p className="whole-machine-tag">{whole} uses the whole machine</p>}
    </div>
  );
}

/** A machine's state in a word. Frosted outranks Online. */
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
  const paused = useQuery({
    queryKey: ["paused-tasks", node],
    queryFn: () => api.get("/owner/nodes/{node}/paused-tasks", node),
    retry: false,
    refetchInterval: 30000,
  });
  const workspaces = useQuery(startWorkQuery(node));
  const count = Array.isArray(workspaces.data?.workspaces) ? workspaces.data.workspaces.length : undefined;
  return (
    <p className="machine-counts">
      {count !== undefined && (
        <span>
          {count} {count === 1 ? "workspace" : "workspaces"}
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
  const client = useQueryClient();
  const machines = useMachines();
  const isHub = machines.data?.some((m) => m.node === node && m.role === "hub") === true;
  const headingId = useId();
  const noticeId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const Heading = headingLevel === 2 ? "h2" : "h3";
  const WorkspaceHeading = headingLevel === 2 ? "h3" : "h4";
  const status = useQuery(startWorkQuery(node));
  const data = status.data;
  const pilots = data?.windows_pilots ?? [];
  // What this browser asked of the machine and still waits for; it may answer nothing until then.
  const sent = useSent(node);
  const [asked] = Object.entries(sent);
  const creating = Object.keys(sent).find((name) => sent[name] === "create");
  const refused = useRefusedCreate(node);
  // A create nobody answered for is settled by the list: its workspace is there after all.
  const arrived =
    refused?.unknown === true &&
    [...(Array.isArray(data?.workspaces) ? data.workspaces : []), ...pilots].some(
      (workspace) => workspace.name === refused.name,
    );
  useEffect(() => {
    if (arrived) setRefusedCreate(client, node);
  }, [arrived, client, node]);
  const now = useNow();
  const doing = (name: string, state: string) => {
    const mine = sent[name];
    // Frosted is the state to show: nothing starts or stops on this machine until it is thawed.
    if (data?.frozen) return undefined;
    return mine === "start" || mine === "stop" ? mine : waitingOn(status, name, state, now);
  };
  const wholeMachine = data?.whole_machine || null;
  const machineInfo = machines.data?.find((m) => m.node === node);
  const machineName = machine ?? machineInfo?.name ?? node;
  const offline = machineInfo?.state === "Offline";
  // The last listing is kept when a refresh fails; it is then history and must say so. When the
  // hub itself is silent the banner already says it for every machine at once.
  const hubSilent = hubStale(useHubLink());
  const lastKnown = status.isError && Array.isArray(data?.workspaces);
  // While the first-run guide offers "New workspace" as its next step, the header leaves it to the guide.
  // "Models are on" is the machine's to say; whether an account is connected is only the hub's.
  const accounts = useQuery({ ...modelsQuery, enabled: firstRun });
  const guided = data?.chatgpt?.state === "done" && (!firstRun || (accounts.data?.accounts.length ?? 0) > 0);
  const guideOffers = firstRun && guided && data?.workspaces?.length === 0 && !data.windows_pilots?.length;
  // Closing the form returns focus to whichever button opened it.
  const wasOpen = useRef(createOpen);
  useEffect(() => {
    if (wasOpen.current && !createOpen) {
      triggerRef.current?.focus();
      // The form said why a create was refused; only a doubt is still worth a line in the list.
      if (refused && !refused.unknown) setRefusedCreate(client, node);
    }
    wasOpen.current = createOpen;
  }, [createOpen, refused, client, node]);
  const header = newWorkspace ? (
    <div className="machine-work-head">
      <div className="machine-work-name">
        <VegIcon name={machineName} />
        <Heading id={headingId}>{machine ?? "Workspaces"}</Heading>
        {isHub && <span className="state-pill state-hub">Hub</span>}
        {/* Said beside the name, where a phone shows it too. A healthy machine says nothing. */}
        {offline && <span className="state-pill state-offline">Offline</span>}
        {data?.frozen && !offline && <span className="state-pill state-frost">Frosted</span>}
      </div>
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
          This machine is frosted.{" "}
          <a href={`/machines#machine-${encodeURIComponent(node)}`}>Thaw {machineName}</a>
        </p>
      )}
      {status.isPending && <p role="status">Checking workspaces…</p>}
      {/* The form says this itself while it is open; the owner may have closed it or come back. */}
      {creating && !createOpen && !lastKnown && (
        <p role="status" className="machine-note">
          Creating {visibleText(creating, true)}. This can take a few minutes.
        </p>
      )}
      {refused && !arrived && !createOpen && (
        <p role="alert" className="machine-note create-refused">
          {refused.unknown
            ? refused.why
            : `${visibleText(refused.name, true)} was not created. ${refused.why}`}{" "}
          <Button type="button" variant="ghost" size="xs" onClick={() => setRefusedCreate(client, node)}>
            Dismiss
          </Button>
        </p>
      )}
      {/* A machine that is offline is not busy: whatever it was asked, it has stopped answering. */}
      {hubSilent && lastKnown ? null : lastKnown && asked && !offline ? (
        <p role="status" className="stale-note">
          {machineName} is busy {{ start: "starting", stop: "stopping", create: "creating" }[asked[1]]}{" "}
          {asked[0]}. It answers again when that is done.
        </p>
      ) : lastKnown ? (
        <p role="status" className="stale-note">
          {machineName} stopped answering {ago(status.dataUpdatedAt, now)}. These are its last known
          workspaces.
        </p>
      ) : status.error ? (
        offline ? (
          <OfflineNote machine={machineInfo} name={machineName} />
        ) : (
          // Not yet offline to the hub, and nothing to blame it for: a busy or restarting machine
          // answers late. The hub's own silence is the banner's to report.
          !hubSilent && (
            <p role="status" className="machine-note">
              {machineName} is not answering right now. Canopy keeps asking.
            </p>
          )
        )
      ) : (
        data &&
        !Array.isArray(data.workspaces) && (
          <p role="alert">{machineName} could not list its workspaces. Try again shortly.</p>
        )
      )}
      {Array.isArray(data?.workspaces) &&
        (data.workspaces.length || pilots.length ? (
          <ul className="workspace-cards" data-stale={(lastKnown && !asked) || undefined}>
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
                    doing={doing(workspace.name, workspace.state)}
                  />
                </div>
                <p className="workspace-card-meta">
                  {workspace.cpus && <span>{workspace.cpus} vCPU</span>}
                  {workspace.memory && <span>{spaced(workspace.memory)} RAM</span>}
                  <span>{workspace.size ? `${spaced(workspace.size)} disk` : "Disk size unavailable"}</span>
                  {workspace.delete_blocked_reason && <span className="tag warn">Incomplete</span>}
                </p>
                <div className="workspace-card-foot">
                  <WorkspaceCardFoot node={node} name={workspace.name} state={workspace.state} />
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
                  <WorkingPill
                    state={shownState(pilot.state, data.frozen) ?? pilot.state}
                    doing={doing(pilot.name, pilot.state)}
                  />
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
        ) : createOpen || creating ? null : firstRun ? (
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
function WorkspaceCardFoot({ node, name, state }: { node: string; name: string; state: string }) {
  const action = useWorkspaceAction(node, name, state);
  // A start in flight is still this card's button: the machine lists the workspace as Running
  // long before the start has ended.
  const stopped = state === "Stopped" || (action.busy && action.action === "start");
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
          disabled={action.busy || !action.available}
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
  // Not known yet is said; all well is not.
  if (query.isPending) return <p role="status">Checking this machine…</p>;
  if (!query.isError && !active.length) return null;
  return (
    <section>
      <h3>Needs attention</h3>
      {query.isError ? (
        <p>Canopy could not ask this machine what needs attention. It asks again shortly.</p>
      ) : (
        <ul>
          {active.map((a) => (
            <li key={`${a.id}-${a.rule}`}>
              {alertReason(a.rule)}
              {alertReason(a.rule) === "Disk almost full" &&
                ". Delete a workspace you no longer need, or clear files inside one."}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
