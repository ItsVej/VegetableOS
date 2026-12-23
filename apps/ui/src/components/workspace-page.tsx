import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate, useRouterState } from "@tanstack/react-router";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import type * as React from "react";
import { visibleText } from "@/lib/approval";
import { useNow } from "@/lib/age";
import { hubStale, useHubLink } from "@/lib/hub-link";
import { metricsQuery, startWorkQuery, useMachines, useSent, waitingOn } from "@/lib/machines";
import { spaced } from "@/lib/utils";
import { Icon } from "./shell";
import { OfflineNote } from "./nodes";
import type { Setup } from "./start-work";
import { Button } from "./ui/button";
import { useMachineNames, VegIcon } from "./vegetables";
import { ActionMessages, useWorkspaceAction } from "./workspace-action";
import { type NetworkPolicy, useWorkspaceNetwork } from "./workspace-network";
import { StatusPill, shownState } from "./workspace-status";

export type Tab = "setup" | "terminal" | "desktop" | "agent-context" | "network" | "settings";
export type Workspace = NonNullable<Setup["workspaces"]>[number];
export const tabs: [Tab, string][] = [
  ["setup", "Set up"],
  ["terminal", "Terminal"],
  ["desktop", "Desktop"],
  ["agent-context", "Instructions"],
  ["network", "Network"],
  ["settings", "Settings"],
];
const tabPath = (tab: Tab) => `/workspaces/$node/$workspace/${tab}` as const;

export function useWorkspaceListing(node: string) {
  return useQuery(startWorkQuery(node));
}
export function useWorkspace(node: string, name: string) {
  const listing = useWorkspaceListing(node);
  const sent = useSent(node)[name];
  const workspaces = Array.isArray(listing.data?.workspaces) ? listing.data.workspaces : undefined;
  const workspace = workspaces?.find((w) => w.name === name);
  const windows = listing.data?.windows_pilots?.find((w) => w.name === name);
  const waiting = waitingOn(listing, name, (workspace ?? windows)?.state, useNow());
  return {
    listing,
    workspace,
    windows,
    workspaces,
    /** A start this browser sent, or one its machine is still at. */
    starting: sent === "start" || waiting === "start",
    stopping: sent === "stop" || waiting === "stop",
  };
}
export function WorkspacePage({
  node,
  workspace: name,
  kind,
  children,
}: {
  node: string;
  workspace: string;
  kind: "windows" | undefined;
  children: ReactNode;
}) {
  const routeId = useRouterState({ select: (s) => s.matches.at(-1)?.routeId ?? "" });
  const tab: Tab = tabs.find(([id]) => routeId.endsWith(`/${id}`))?.[0] ?? "setup";
  const { listing, workspace, windows } = useWorkspace(node, name);
  const selected = kind === "windows" ? windows : workspace;
  const machineName = useMachineNames()(node);
  // The hub's own silence is the banner's to report, once, for every machine.
  const hubSilent = hubStale(useHubLink());
  const machine = useMachines().data?.find((m) => m.node === node);
  const offline = machine?.state === "Offline";
  // An offline machine lists nothing, but the address still names the workspace.
  const shownName = selected || listing.isPending || offline ? visibleText(name, true) : "Workspace";
  const action = useWorkspaceAction(node, name, selected?.state, kind);
  const metrics = useQuery(metricsQuery(node));
  const alerted = (rule: string) =>
    metrics.data?.active_alerts?.some((a) => a.rule === rule && a.workspace === (kind ? name : `ws-${name}`));
  const navigate = useNavigate();
  // A machine lists a workspace as Running as soon as it has booted, long before the start has
  // ended. Until then it is starting, and nothing here offers what only a running one can do.
  const running = selected?.state === "Running" && !action.busy;
  // A phone shows a few tabs at a time: bring the current one into view instead of leaving the
  // strip where it was.
  const strip = useRef<HTMLElement>(null);
  const shown = Boolean(selected);
  useEffect(() => {
    if (!shown) return;
    strip.current
      ?.querySelector<HTMLElement>(`[data-tab="${tab}"]`)
      ?.scrollIntoView?.({ inline: "center", block: "nearest" });
  }, [tab, shown]);
  const sections =
    kind === "windows" && !windows?.context_supported ? tabs.filter(([id]) => id !== "agent-context") : tabs;
  if (windows && kind === "windows" && !sections.some(([id]) => id === tab))
    return <Navigate to={tabPath("setup")} params={{ node, workspace: name }} search={{ kind }} replace />;
  return (
    <main className="workspace-page">
      <nav className="crumbs" aria-label="Breadcrumb">
        <Link to="/workspaces" activeOptions={{ exact: true }}>
          <Icon name="arrow-left" /> Workspaces
        </Link>
      </nav>
      <header className="workspace-header">
        <div className="workspace-title">
          <h1>{shownName}</h1>
          <StatusPill
            state={
              shownState(selected?.state, listing.data?.frozen) ??
              (listing.isPending ? "Checking…" : "Unknown")
            }
            busy={action.busy}
            busyLabel={action.action === "start" ? "Starting…" : "Stopping…"}
          />
          <p className="workspace-meta">
            <VegIcon name={machineName} />
            {machineName}
          </p>
        </div>
        {selected && (
          <div className="workspace-actions">
            {running && tab !== "setup" && (
              <Link
                // On Set up the steps hold this action; elsewhere the header offers a quiet way back to it.
                className="button-primary button-quiet"
                to={tabPath("setup")}
                params={{ node, workspace: name }}
                search={kind ? { kind } : {}}
                hash="connect"
              >
                Connect T3 Code
              </Link>
            )}
            {(!running || kind === "windows") && (
              <Button
                type="button"
                aria-label={action.accessibleLabel}
                aria-busy={action.busy}
                disabled={action.busy || !action.available}
                onClick={() => void action.run()}
              >
                {action.label}
              </Button>
            )}
            {(!kind || windows?.delete_supported || running) && (
              <Menu
                label="More actions"
                items={[
                  ...(running && !kind && action.available
                    ? [
                        {
                          label: "Stop workspace",
                          ariaLabel: action.accessibleLabel,
                          onSelect: () => void action.run(),
                        },
                      ]
                    : []),
                  ...(running && action.available
                    ? [{ label: "Turn off now…", danger: true, onSelect: action.turnOff }]
                    : []),
                  ...(!kind || windows?.delete_supported
                    ? [
                        {
                          label: "Delete workspace…",
                          danger: true,
                          onSelect: () =>
                            void navigate({
                              to: tabPath("settings"),
                              params: { node, workspace: name },
                              search: kind ? { kind } : {},
                              hash: "danger-zone",
                            }),
                        },
                      ]
                    : []),
                ]}
              />
            )}
          </div>
        )}
        <div className="workspace-feedback">
          <ActionMessages message={action.message} failed={action.failed} />
        </div>
      </header>
      {listing.data?.frozen && (
        <p className="notice notice-frost" role="alert">
          <strong>{machineName} is frosted.</strong>{" "}
          <a href={`/machines#machine-${encodeURIComponent(node)}`}>Thaw this machine</a>
        </p>
      )}
      {alerted("workspace_off") && selected?.state === "Stopped" && !action.busy && (
        <p className="notice" role="alert">
          <strong>{shownName} did not stay on.</strong> Nobody turned it off. {machineName} tried to start it
          again, and gave up. Nothing was deleted. Start it to try once more.
        </p>
      )}
      {alerted("stuck_vm") && running && (
        <p className="notice" role="alert">
          <strong>{shownName} looks stuck.</strong> It shows no sign of activity. Stop it, then start it
          again. If it does not stop, choose Turn off now under More actions.
        </p>
      )}
      {listing.isPending && <p role="status">Checking workspaces…</p>}
      {/* A machine may answer nothing until a start has ended. That is not the machine going away,
          but one the hub calls offline has gone away, whatever it was asked to do. */}
      {listing.error &&
        !hubSilent &&
        (offline && machine ? (
          <OfflineNote machine={machine} name={machineName} />
        ) : (
          !action.busy && <p role="status">{machineName} is not answering right now. Canopy keeps asking.</p>
        ))}
      {listing.data && !Array.isArray(listing.data.workspaces) && (
        <p role="alert">{machineName} could not list its workspaces. Try again shortly.</p>
      )}
      {listing.isSuccess && Array.isArray(listing.data?.workspaces) && !selected && (
        <p role="status">Workspace not found on this machine. Return to Workspaces to check its name.</p>
      )}
      {selected && (
        <>
          <nav className="tabs" aria-label="Workspace sections" ref={strip}>
            {sections.map(([id, label]) => (
              <Link
                key={id}
                to={tabPath(id)}
                params={{ node, workspace: name }}
                search={kind ? { kind } : {}}
                activeProps={{ "aria-current": "page" }}
                data-tab={id}
              >
                {label}
              </Link>
            ))}
          </nav>
          <div className="workspace-body" data-tab={tab}>
            <div className="workspace-main">{children}</div>
            {tab === "setup" && <Rail node={node} workspace={selected} kind={kind} />}
          </div>
        </>
      )}
    </main>
  );
}

function Rail({
  node,
  workspace,
  kind,
}: {
  node: string;
  workspace: Workspace;
  kind: "windows" | undefined;
}) {
  return (
    <aside className="workspace-rail" aria-label="Workspace summary">
      <section>
        <h2 className="rail-title">Workspace</h2>
        <dl className="facts">
          <div>
            <dt>Disk</dt>
            <dd>{workspace.size ? spaced(workspace.size) : "Unavailable"}</dd>
          </div>
          <div>
            <dt>CPUs</dt>
            <dd>{workspace.cpus ?? "Unavailable"}</dd>
          </div>
          <div>
            <dt>Memory</dt>
            <dd>{workspace.memory ? spaced(workspace.memory) : "Unavailable"}</dd>
          </div>
        </dl>
        {workspace.state === "Stopped" && (
          <p className="rail-note">Stopped workspaces use no CPU or memory.</p>
        )}
      </section>
      {!kind && <NetworkSummary node={node} workspace={workspace.name} />}
    </aside>
  );
}

function NetworkSummary({ node, workspace }: { node: string; workspace: string }) {
  const network = useWorkspaceNetwork(node, workspace);
  const policy = network.data?.policy;
  const boxes: [keyof NetworkPolicy, string][] = [
    ["other_workspaces", "Other workspaces"],
    ["local_network", "Local network"],
    ["internet", "Internet"],
  ];
  return (
    <section>
      <h2 className="rail-title">Network</h2>
      {network.isError ? (
        <p className="rail-note">Network settings unavailable.</p>
      ) : (
        <ul className="net-badges" aria-label="Network access">
          {boxes.map(([box, label]) => (
            <li key={box} data-on={policy ? policy[box] : undefined}>
              <span className="status-pill-dot" aria-hidden="true" />
              {label}: {policy ? (policy[box] ? "allowed" : "off") : "…"}
            </li>
          ))}
        </ul>
      )}
      <Link className="rail-link" to={tabPath("network")} params={{ node, workspace }}>
        Change network access
        <Icon name="arrow-right" />
      </Link>
    </section>
  );
}

type MenuItem = {
  label: string;
  ariaLabel?: string;
  onSelect: () => void;
  disabled?: boolean;
  danger?: boolean;
};
export function Menu({ label, items }: { label: string; items: MenuItem[] }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    root.current?.querySelector<HTMLElement>("[role=menuitem]:not(:disabled)")?.focus();
    const away = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  const move = (delta: number) => {
    const items = [...(root.current?.querySelectorAll<HTMLElement>("[role=menuitem]:not(:disabled)") ?? [])];
    const index = items.indexOf(document.activeElement as HTMLElement);
    items.at((index + delta + items.length) % items.length)?.focus();
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Escape" && open) {
      event.preventDefault();
      setOpen(false);
      trigger.current?.focus();
    } else if (open && event.key === "ArrowDown") {
      event.preventDefault();
      move(1);
    } else if (open && event.key === "ArrowUp") {
      event.preventDefault();
      move(-1);
    }
  };
  const onBlur = (event: React.FocusEvent) => {
    if (!root.current?.contains(event.relatedTarget as Node)) setOpen(false);
  };
  return (
    <div className="menu" ref={root}>
      <Button
        ref={trigger}
        type="button"
        variant="outline"
        size="icon-lg"
        className="menu-trigger"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen(!open)}
        onKeyDown={onKeyDown}
        onBlur={onBlur}
      >
        <Icon name="more" />
      </Button>
      {open && (
        <div
          id={id}
          role="menu"
          aria-label={label}
          className="menu-list"
          onKeyDown={onKeyDown}
          onBlur={onBlur}
        >
          {items.map((item) => (
            <button
              key={item.label}
              type="button"
              role="menuitem"
              className={item.danger ? "danger" : undefined}
              aria-label={item.ariaLabel}
              disabled={item.disabled}
              onClick={() => {
                setOpen(false);
                item.onSelect();
              }}
            >
              {item.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
