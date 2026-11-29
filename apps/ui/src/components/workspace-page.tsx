import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate, useRouterState } from "@tanstack/react-router";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import type * as React from "react";
import { request } from "@/lib/api";
import { visibleText } from "@/lib/approval";
import { useMachines } from "@/lib/machines";
import { spaced } from "@/lib/utils";
import { Icon } from "./shell";
import type { Setup } from "./start-work";
import { Button } from "./ui/button";
import { useMachineNames } from "./vegetables";
import { ActionMessages, useWorkspaceAction } from "./workspace-action";
import { type NetworkPolicy, useWorkspaceNetwork } from "./workspace-network";
import { StatusPill } from "./workspace-status";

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
  return useQuery({
    queryKey: ["start-work", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<Setup>,
    retry: false,
    refetchInterval: 30000,
  });
}
export function useWorkspace(node: string, name: string) {
  const listing = useWorkspaceListing(node);
  const workspaces = Array.isArray(listing.data?.workspaces) ? listing.data.workspaces : undefined;
  return {
    listing,
    workspace: workspaces?.find((w) => w.name === name),
    windows: listing.data?.windows_pilots?.find((w) => w.name === name),
    workspaces,
  };
}
export function useIsHub(node: string) {
  const machines = useMachines();
  return machines.data?.some((m) => m.node === node && m.role === "hub") === true;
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
  const shownName = selected || listing.isPending ? visibleText(name, true) : "Workspace";
  const action = useWorkspaceAction(node, name, selected?.state, kind);
  const navigate = useNavigate();
  const running = selected?.state === "Running";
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
            state={selected?.state ?? (listing.isPending ? "Checking…" : "Unknown")}
            busy={action.busy}
            busyLabel={action.action === "start" ? "Starting…" : "Stopping…"}
          />
          <p className="workspace-meta">
            <Icon name="machines" />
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
            {(!kind || windows?.delete_supported) && (
              <Menu
                label="More actions"
                items={[
                  ...(running && !kind
                    ? [
                        {
                          label: action.busy ? "Stopping…" : "Stop workspace",
                          ariaLabel: action.accessibleLabel,
                          disabled: action.busy,
                          onSelect: () => void action.run(),
                        },
                      ]
                    : []),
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
        <p className="notice" role="alert">
          <strong>{machineName} is frosted.</strong> Agents on it are stopped.{" "}
          <a href={`/settings/machines#machine-${encodeURIComponent(node)}`}>Thaw this machine</a>
        </p>
      )}
      {listing.isPending && <p role="status">Checking workspaces…</p>}
      {(listing.error || (listing.data && !Array.isArray(listing.data.workspaces))) && (
        <p role="alert">Workspace listing unavailable. Try again when this machine returns.</p>
      )}
      {listing.isSuccess && Array.isArray(listing.data?.workspaces) && !selected && (
        <p role="status">Workspace not found on this machine. Return to Workspaces to check its name.</p>
      )}
      {selected && (
        <>
          <nav className="tabs" aria-label="Workspace sections">
            {sections.map(([id, label]) => (
              <Link
                key={id}
                to={tabPath(id)}
                params={{ node, workspace: name }}
                search={kind ? { kind } : {}}
                activeProps={{ "aria-current": "page" }}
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
