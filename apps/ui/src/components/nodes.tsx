import { visibleText } from "@/lib/approval";
import { WorkspaceUsage } from "./workspace-usage";
import { WorkspaceMcp } from "./workspace-mcp";
import { WorkspaceAgents } from "./workspace-agents";
import { WorkspaceSkills } from "./workspace-skills";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { api, request } from "@/lib/api";
import { useMachines } from "@/lib/machines";
import { Gauge, NodeMetrics } from "@/routes/monitoring/-metrics";
import { relativeTime } from "./records";
import { RepositoryBinding } from "./repository-binding";
import { Icon } from "./shell";
import type { Setup } from "./start-work";
import { Button } from "./ui/button";
import { type Machine, VegIcon } from "./vegetables";
import { WorkspaceNetwork } from "./workspace-network";
import { WorkspaceAction } from "./workspace-action";
import { WorkspaceDelete } from "./workspace-delete";
import { DesktopConnectionGuide } from "./desktop-connection-guide";

export function Nodes({ fleetView = false, welcome }: { fleetView?: boolean; welcome?: ReactNode }) {
  const [selected, setSelected] = useState(() =>
    location.hash.startsWith("#machine-") ? decodeURIComponent(location.hash.slice(9)) : "",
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
  const seen = useQuery({
    queryKey: ["metric-nodes"],
    queryFn: () => request("GET", "/owner/metrics") as Promise<{ node: string; last_seen: number }[]>,
    retry: false,
  });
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
      <h2 id="nodes-title" className={fleetView ? "sr-only" : undefined}>
        {fleetView ? "Machines" : "Your garden"}
      </h2>
      {!fleetView && (
        <a className="see-all" href="/machines">
          See all →
        </a>
      )}
      {fleetView && nodes.data && (
        <p className="subtitle">
          {nodes.data.length} machines · <FleetCounts nodes={nodes.data.map((n) => n.node)} />
        </p>
      )}
      {nodes.isPending && <p role="status">Checking on your machines…</p>}
      {nodes.error && <p role="alert">Machines unavailable. Try again when the hub returns.</p>}
      {nodes.data?.length === 0 && <p>No machines here yet. Adopt a machine below to begin.</p>}
      <div className={fleetView && selected ? "fleet-layout" : undefined}>
        <div className="fleet-overview">
          <ul className="node-grid">
            {nodes.data?.map((n) => (
              <li key={n.node} className={selected === n.node ? "selected" : undefined}>
                <VegIcon name={n.name} />
                <h3>{n.name || "Unnamed machine"}</h3>
                {(hardwareName(n) || n.role === "hub") && (
                  <p className="muted machine-hardware">
                    {hardwareName(n)}
                    {n.role === "hub" && <span className="state-pill">Hub</span>}
                  </p>
                )}
                <p className="state-pill">{n.state}</p>
                <MachineMeters node={n.node} onAlert={() => setSelected(n.node)} />
                <button
                  type="button"
                  className="card-open"
                  aria-expanded={selected === n.node}
                  onClick={() => setSelected(selected === n.node ? "" : n.node)}
                >
                  View machine →
                </button>
              </li>
            ))}
          </ul>
          {welcome}
        </div>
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
            <div className="drawer-head">
              <VegIcon name={nodes.data?.find((n) => n.node === selected)?.name ?? ""} />
              <div>
                <h2>{nodes.data?.find((n) => n.node === selected)?.name ?? "Machine"}</h2>

                <span className="state-pill">
                  {nodes.data?.find((n) => n.node === selected)?.state ?? "Unknown"}
                </span>
                <p className="muted">
                  Seen {relativeTime(seen.data?.find((n) => n.node === selected)?.last_seen ?? 0)}
                </p>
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
            <NodeMetrics
              node={selected}
              name={nodes.data?.find((n) => n.node === selected)?.name ?? "Machine"}
              lastSeen={
                Array.isArray(seen.data) ? (seen.data.find((n) => n.node === selected)?.last_seen ?? 0) : 0
              }
            >
              <Workspaces key={selected} node={selected} compact />
              <MachineWork node={selected} />
            </NodeMetrics>
          </aside>
        )}
      </div>
    </section>
  );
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
  const paused = useQuery({
    queryKey: ["paused-tasks", node],
    queryFn: () => api.get("/owner/nodes/{node}/paused-tasks", node),
    retry: false,
  });
  const items = Array.isArray(tasks.data) ? (tasks.data.find((n) => n.node === node)?.items ?? []) : [];
  const pausedItems = Array.isArray(paused.data) ? paused.data : [];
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
      {pausedItems.length > 0 && (
        <>
          <h3>Paused tasks</h3>
          <ul>
            {pausedItems.map((task) => (
              <li key={task}>{task} — paused</li>
            ))}
          </ul>
        </>
      )}
      <a href="/workspaces">Manage workspaces →</a>
    </section>
  );
}
function MachineMeters({ node, onAlert }: { node: string; onAlert: () => void }) {
  const tasks = useTasks();
  const metrics = useQuery({
    queryKey: ["metrics", node],
    queryFn: () =>
      request("GET", `/owner/nodes/${encodeURIComponent(node)}/metrics`) as Promise<{
        points: { observed_at: number; metrics: Record<string, number> }[];
        workspaces: string[];
        alerts?: { id: number }[];
      }>,
    retry: false,
    refetchInterval: 60000,
  });
  useEffect(() => {
    if (metrics.data?.alerts?.some((a) => location.hash === `#alert-${a.id}`)) onAlert();
  }, [metrics.data, onAlert]);
  const workspaces = useQuery({
    queryKey: ["start-work", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<Setup>,
    retry: false,
    refetchInterval: 30000,
  });
  const count = Array.isArray(workspaces.data?.workspaces) ? workspaces.data.workspaces.length : undefined;
  const taskCount = Array.isArray(tasks.data)
    ? tasks.data.find((n) => n.node === node)?.items?.length
    : undefined;
  return (
    <div className="machine-meters">
      {Array.isArray(metrics.data?.points) && (
        <>
          <Gauge name="cpu_percent" points={metrics.data.points} />
          <Gauge name="memory_percent" points={metrics.data.points} />
          {metrics.data.points.some((p) => Number.isFinite(p.metrics.battery_percent)) && (
            <Gauge name="battery_percent" points={metrics.data.points} />
          )}
          {metrics.data.points.some((p) => Number.isFinite(p.metrics.pool_data_percent)) && (
            <Gauge name="pool_data_percent" points={metrics.data.points} />
          )}
        </>
      )}
      <div className="machine-counts">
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
      </div>
    </div>
  );
}

function FleetCounts({ nodes }: { nodes: string[] }) {
  const tasks = useTasks();
  const listings = useQueries({
    queries: nodes.map((node) => ({
      queryKey: ["start-work", node],
      queryFn: () =>
        request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<{
          workspaces: Setup["workspaces"];
        }>,
      retry: false,
    })),
  });
  const workspaces = listings.every((m) => Array.isArray(m.data?.workspaces))
    ? listings.reduce((n, m) => n + (m.data?.workspaces?.length ?? 0), 0)
    : undefined;
  const rows = Array.isArray(tasks.data) ? tasks.data : [];
  return (
    <span>
      {workspaces !== undefined && `${workspaces} ${workspaces === 1 ? "workspace" : "workspaces"} · `}
      {tasks.isSuccess &&
        `${rows.reduce((n, r) => n + (r.items?.length ?? 0), 0)} ${rows.reduce((n, r) => n + (r.items?.length ?? 0), 0) === 1 ? "task" : "tasks"}`}
    </span>
  );
}

export function Workspaces({
  node,
  machine,
  headingLevel = 3,
  compact = false,
  selected,
}: {
  node: string;
  machine?: string;
  headingLevel?: 2 | 3;
  compact?: boolean;
  selected?: string;
}) {
  const machines = useMachines();
  const isHub = machines.data?.some((m) => m.node === node && m.role === "hub") === true;
  const headingId = useId();
  const Heading = headingLevel === 2 ? "h2" : "h3";
  const WorkspaceHeading = headingLevel === 2 ? "h3" : "h4";
  const SetupHeading = selected ? "h2" : headingLevel === 2 ? "h4" : "h5";
  const StepHeading = selected ? "h3" : headingLevel === 2 ? "h5" : "h6";
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const status = useQuery({
    queryKey: ["start-work", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<Setup>,
    retry: false,
    refetchInterval: 30000,
  });
  const data = status.data;
  async function connect(workspace: string, enabled: boolean) {
    setBusy(true);
    try {
      await request("POST", `/owner/nodes/${encodeURIComponent(node)}/t3-connect`, { workspace, enabled });
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setMessage("Review T3 Connect in Approvals. Approval stops this workspace; start it again afterwards.");
    } catch {
      setMessage("T3 Connect could not be prepared. No approval was granted.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="machine-work workspace-list" aria-labelledby={headingId} key={node}>
      {selected ? (
        <h1 id={headingId}>
          {Array.isArray(data?.workspaces) && data.workspaces.some((w) => w.name === selected)
            ? visibleText(selected, true)
            : "Workspace"}
        </h1>
      ) : (
        <Heading id={headingId}>{machine ?? "Workspaces"}</Heading>
      )}
      {isHub &&
        !selected &&
        data?.orphan_repository_bindings?.map((binding) => (
          <div key={binding.name}>
            <p>Missing workspace: {binding.name}. Unbind its repository before recovering retained state.</p>
            <RepositoryBinding node={node} workspace={binding.name} status={binding} />
          </div>
        ))}
      {status.isPending && <p role="status">Checking workspaces…</p>}
      {(status.error || (data && !Array.isArray(data.workspaces))) && (
        <p role="alert">Workspace listing unavailable. Try again when this machine returns.</p>
      )}
      {Array.isArray(data?.workspaces) &&
        (data.workspaces.length ? (
          <ul>
            {data.workspaces
              .filter((workspace) => !selected || workspace.name === selected)
              .map((workspace) =>
                compact ? (
                  <li key={workspace.name}>
                    {!selected && <WorkspaceHeading>{visibleText(workspace.name, true)}</WorkspaceHeading>}
                    <p>
                      {workspace.state || "Unknown state"} · {workspace.size || "Disk size unavailable"}
                    </p>
                    <a
                      href={`/workspaces/${encodeURIComponent(node)}/${encodeURIComponent(workspace.name)}/`}
                    >
                      Set up {visibleText(workspace.name, true)}
                    </a>
                  </li>
                ) : (
                  <li key={workspace.name}>
                    {!selected && <WorkspaceHeading>{visibleText(workspace.name, true)}</WorkspaceHeading>}
                    <section className="workspace-setup" aria-label="Set up">
                      <SetupHeading>Set up</SetupHeading>
                      <section className="t3-step">
                        <StepHeading>T3 Code</StepHeading>
                        <p>
                          Connect from your computer to work here. Models run through the hub’s CLIProxyAPI.
                        </p>
                        <p>Desktop connection is not tested by Canopy.</p>
                        <details>
                          <summary>Set up T3 Code</summary>
                          <DesktopConnectionGuide workspaceName={workspace.name} />
                        </details>
                      </section>
                      <WorkspaceSetup target={`${node}/${workspace.name}`} />
                      <WorkspaceNetwork node={node} workspace={workspace.name} />
                    </section>
                    <SetupHeading>Agent</SetupHeading>
                    <p>
                      {machine && `${machine} · `}
                      {workspace.state || "Unknown state"}
                    </p>
                    <p
                      role={
                        workspace.mcp_delivery === "error" ||
                        workspace.mcp_delivery === "template-refresh-required"
                          ? "alert"
                          : undefined
                      }
                    >
                      VegetableOS MCP:{" "}
                      {workspace.mcp_delivery === "ready"
                        ? "Registered"
                        : workspace.mcp_delivery === "template-refresh-required"
                          ? "System refresh required: veg-guest is missing or unusable."
                          : workspace.mcp_delivery === "error"
                            ? "Registration failed. Check CLI configuration syntax and paths, then start again. Existing settings were preserved."
                            : "Not checked. Start this workspace to register the MCP."}
                    </p>
                    <div className="workspace-action-row my-2">
                      <WorkspaceAction node={node} name={workspace.name} state={workspace.state} />
                    </div>
                    <WorkspaceUsage node={node} workspace={workspace.name} />
                    <details>
                      <summary>More workspace options</summary>{" "}
                      {isHub ? (
                        <RepositoryBinding
                          node={node}
                          workspace={workspace.name}
                          status={workspace.repository_binding}
                        />
                      ) : (
                        <p>Repository binding is available only on the hub.</p>
                      )}
                      <p>T3 Connect: {workspace.t3_connect ? "Enabled" : "Disabled"}</p>
                      <dl className="grid grid-cols-2 sm:grid-cols-3 gap-x-4 gap-y-2 text-sm my-3 p-3 bg-muted/20 rounded-md">
                        {[
                          ["Disk", workspace.size],
                          ["CPUs", workspace.cpus],
                          ["Memory", workspace.memory],
                          ["System version", workspace.template],
                        ].map(([label, value]) => (
                          <div key={label} className="flex flex-col">
                            <dt className="text-xs text-muted-foreground font-medium">{label}</dt>
                            <dd className="font-mono text-sm">{value ?? "Unavailable"}</dd>
                          </div>
                        ))}
                        <div className="flex flex-col">
                          <dt className="text-xs text-muted-foreground font-medium">Created</dt>
                          <dd className="text-sm">
                            {workspace.created_at ? (
                              <time dateTime={workspace.created_at}>
                                {new Date(workspace.created_at).toLocaleString()}
                              </time>
                            ) : (
                              "Unavailable"
                            )}
                          </dd>
                        </div>
                      </dl>
                      <div className="workspace-controls flex flex-col gap-3 my-3">
                        <div className="workspace-t3-row flex items-center gap-3">
                          <Button
                            type="button"
                            variant="outline"
                            disabled={busy}
                            onClick={() => void connect(workspace.name, !workspace.t3_connect)}
                          >
                            {workspace.t3_connect ? "Disable T3 Connect" : "Enable T3 Connect"}
                          </Button>
                          <a className="text-sm underline" href="/approvals">
                            Review in Approvals
                          </a>
                        </div>
                      </div>
                      {(workspace.t3_connect || message.includes("T3 Connect")) && (
                        <>
                          <p className="t3-warning">
                            Any process in this workspace can run cloudflared with an attacker tunnel token
                            over TCP 7844, opening a bidirectional internet channel and effectively ending
                            egress-allowlist protection for this workspace.
                          </p>
                          <p>
                            The T3 hosts are not bound to your account. During the one-hour install window,
                            github.com, api.github.com and registry.npmjs.org accept writes with
                            guest-supplied credentials.
                          </p>
                        </>
                      )}
                      <p>
                        Use a dedicated T3 account for the fleet. A compromised workspace can list devices and
                        environments, unlink or untunnel them, and link attacker environments to your apps. It
                        cannot drive other environments according to the upstream T3 source reading on
                        2026-11-03; this was not independently verified.
                      </p>
                      {workspace.t3_connect && (
                        <details>
                          <summary>T3 Connect setup</summary>
                          <p>After passkey approval, start the workspace again, then:</p>
                          <ol>
                            <li>SSH or T3 Code into the workspace.</li>
                            <li>
                              Install T3 if needed: <code>curl -fsSL https://t3.codes/install.sh | sh</code>{" "}
                              (download access expires after one hour).
                            </li>
                            <li>
                              Run <code>t3 connect login --headless</code> and approve the device code in your
                              browser.
                            </li>
                            <li>
                              Run <code>t3 up --connect</code> to start the background service.
                            </li>
                          </ol>
                          <p>
                            Disable with the button and approve with your passkey. This removes the T3 Connect
                            network exceptions; revoke the T3 login separately in your T3 account.
                          </p>
                        </details>
                      )}
                      <div className="danger-zone workspace-danger-zone mt-4 p-4 rounded-lg border border-danger/40 bg-danger/5 dark:bg-danger/10">
                        <StepHeading className="text-sm font-semibold text-danger mb-2">
                          Danger zone
                        </StepHeading>
                        {workspace.delete_blocked_reason === null ? (
                          <WorkspaceDelete node={node} name={workspace.name} />
                        ) : (
                          <p className="text-sm text-muted-foreground">
                            {workspace.delete_blocked_reason ?? "Deletion unavailable: update this machine."}
                          </p>
                        )}
                      </div>
                    </details>
                  </li>
                ),
              )}
          </ul>
        ) : (
          <p>No workspaces on this machine yet.</p>
        ))}
      {selected &&
        status.isSuccess &&
        Array.isArray(data?.workspaces) &&
        !data.workspaces.some((w) => w.name === selected) && (
          <p role="status">Workspace not found on this machine. Return to Workspaces to check its name.</p>
        )}
      {message && <p role="status">{message}</p>}
    </section>
  );
}

function WorkspaceSetup({ target }: { target: string }) {
  const [open, setOpen] = useState(false);
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>Skills, AGENTS.md and MCP servers</summary>
      {open && (
        <>
          <WorkspaceSkills workspace={target} />
          <WorkspaceAgents workspace={target} />
          <WorkspaceMcp workspace={target} />
        </>
      )}
    </details>
  );
}
