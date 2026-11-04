import { useMachines } from "@/lib/machines";
import { useState } from "react";
import { StartWork } from "./start-work";
import { UpdateNotice } from "./updates";
import { useQueries, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { api, request } from "@/lib/api";
import { Nodes } from "./nodes";
import { ActivityList, relativeTime } from "./records";
import { Icon } from "./shell";
import { approvalTitle, useMachineNames } from "./vegetables";

type Node = { node: string; last_seen: number };
type Measurements = {
  points?: { observed_at?: number; metrics?: Record<string, number> }[];
  active_alerts?: {
    id: number | null;
    rule: string;
    workspace: string;
    observed_at: number | null;
    metrics: Record<string, number>;
    last_seen: number | null;
  }[];
};
export function Today() {
  const [nextSetup, setNextSetup] = useState("");
  const machineName = useMachineNames();
  const fleet = useMachines();
  const fleetPaused =
    Array.isArray(fleet.data) &&
    fleet.data.length > 0 &&
    fleet.data.every((n) => /frost|frozen/i.test(n.state));
  const hour = new Date().getHours();
  const machines = useQuery({
    queryKey: ["metric-nodes"],
    queryFn: () => request("GET", "/owner/metrics") as Promise<Node[]>,
    retry: false,
    refetchInterval: 60000,
  });
  const queue = useQuery({
    queryKey: ["approvals"],
    queryFn: api.queue,
    retry: false,
    refetchInterval: 30000,
  });
  const nodes = Array.isArray(machines.data)
    ? machines.data.filter((n) => n && typeof n.node === "string")
    : [];
  const measurements = useQueries({
    queries: nodes.map((n) => ({
      queryKey: ["metrics", n.node],
      queryFn: () =>
        request("GET", `/owner/nodes/${encodeURIComponent(n.node)}/metrics`) as Promise<Measurements>,
      retry: false,
      refetchInterval: 60000,
    })),
  });
  const pauses = useQueries({
    queries: nodes.map((n) => ({
      queryKey: ["paused-tasks", n.node],
      queryFn: () => api.get("/owner/nodes/{node}/paused-tasks", n.node) as Promise<string[]>,
      retry: false,
      refetchInterval: 30000,
    })),
  });
  const tasks = useQuery({
    queryKey: ["tasks"],
    queryFn: () => request("GET", "/owner/tasks") as Promise<{ items: unknown[] }[]>,
    retry: false,
  });
  const pending = Array.isArray(queue.data) ? queue.data.length : 0;
  const alerts = measurements.flatMap((m, i) =>
    (m.data?.active_alerts ?? [])
      .filter((a) => !a.rule.endsWith("_recovered"))
      .map((a) => ({
        ...a,
        node: nodes[i]?.node ?? "",
        metrics: a.metrics ?? {},
        lastSeen: a.last_seen ?? undefined,
      })),
  );
  const paused = pauses.flatMap((p, i) =>
    (Array.isArray(p.data) ? p.data : []).map((task) => ({ task, node: nodes[i]?.node ?? "" })),
  );
  const isChecking =
    machines.isPending ||
    queue.isPending ||
    fleet.isPending ||
    measurements.some((m) => m.isPending) ||
    pauses.some((p) => p.isPending);
  const nowSec = Date.now() / 1000;
  const knownNodes = Array.isArray(fleet.data) ? fleet.data : [];
  const joiningNodes = knownNodes.filter((k) => /^(joining|adopting|discovered)$/i.test(k.state));
  const actionableNonReadyNodes = knownNodes.filter(
    (k) => !/^ready$/i.test(k.state) && !/^(joining|adopting|discovered)$/i.test(k.state),
  );

  const missingCoverage =
    knownNodes.length > 0 &&
    (nodes.length === 0 || knownNodes.some((k) => !nodes.some((m) => m.node === k.node)));

  const hasStaleTelemetry =
    nodes.length > 0 &&
    nodes.some(
      (n) => typeof n.last_seen !== "number" || !Number.isFinite(n.last_seen) || nowSec - n.last_seen > 180,
    );

  const staleOrMissingNodes = knownNodes.filter((k) => {
    const nodeSeen = nodes.find((n) => n.node === k.node);
    if (!nodeSeen || typeof nodeSeen.last_seen !== "number" || !Number.isFinite(nodeSeen.last_seen)) {
      return true;
    }
    return nowSec - nodeSeen.last_seen > 180;
  });

  const hasMissingAlerts = measurements.some(
    (m) => m.isSuccess && (!m.data || !Array.isArray(m.data.active_alerts)),
  );

  const isUnavailable = machines.isError || queue.isError;
  const isPartial =
    !isUnavailable &&
    (fleet.isError ||
      measurements.some((m) => m.isError) ||
      pauses.some((p) => p.isError) ||
      missingCoverage ||
      hasStaleTelemetry ||
      hasMissingAlerts ||
      tasks.isError);

  const latestObservedSec = Math.max(
    0,
    ...nodes.map((n) => (typeof n.last_seen === "number" && Number.isFinite(n.last_seen) ? n.last_seen : 0)),
    ...measurements.flatMap((m) =>
      (m.data?.active_alerts ?? []).map((a) => a.observed_at || a.last_seen || 0),
    ),
  );
  const lastObservedTime =
    latestObservedSec > 0
      ? new Date(latestObservedSec * 1000).toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        })
      : null;

  const validatedHealthyCount = nodes.filter((n, i) => {
    const isRecent =
      typeof n.last_seen === "number" && Number.isFinite(n.last_seen) && nowSec - n.last_seen < 180;
    const isReady =
      Array.isArray(fleet.data) && fleet.data.some((m) => m.node === n.node && /^ready$/i.test(m.state));
    const m = measurements[i];
    const hasZeroAlerts =
      m?.isSuccess && Array.isArray(m.data?.active_alerts) && m.data.active_alerts.length === 0;
    const p = pauses[i];
    const hasZeroPauses = p?.isSuccess && Array.isArray(p.data) && p.data.length === 0;
    return isRecent && isReady && hasZeroAlerts && hasZeroPauses;
  }).length;

  const readyRecentCount = nodes.filter((n) => {
    const isRecent =
      typeof n.last_seen === "number" && Number.isFinite(n.last_seen) && nowSec - n.last_seen < 180;
    const isReady =
      Array.isArray(fleet.data) && fleet.data.some((m) => m.node === n.node && /^ready$/i.test(m.state));
    return isRecent && isReady;
  }).length;

  const unalertedActionableNodes = actionableNonReadyNodes.filter(
    (k) => !alerts.some((a) => a.node === k.node),
  );
  const totalNeeds = alerts.length + paused.length + pending + unalertedActionableNodes.length;

  return (
    <>
      <header>
        <h1>Good {hour < 12 ? "morning" : hour < 18 ? "afternoon" : "evening"}.</h1>
      </header>
      <div className="status-sentence">
        <span
          className={`status-dot ${isUnavailable ? "status-dot-error" : isPartial || actionableNonReadyNodes.length > 0 ? "status-dot-warning" : ""}`}
          aria-hidden="true"
        />
        <div>
          <strong>
            <span>
              {fleetPaused
                ? "Hub reports agents stopped."
                : isChecking
                  ? "Checking your garden…"
                  : isUnavailable
                    ? "Garden health unavailable."
                    : totalNeeds > 0
                      ? `${totalNeeds} ${totalNeeds === 1 ? "thing needs" : "things need"} you${isPartial ? " (partial health data)" : ""}.`
                      : actionableNonReadyNodes.length > 0
                        ? `${actionableNonReadyNodes.length} ${actionableNonReadyNodes.length === 1 ? "machine needs" : "machines need"} attention.`
                        : joiningNodes.length > 0
                          ? `${joiningNodes.length} ${joiningNodes.length === 1 ? "machine joining" : "machines joining"}.`
                          : isPartial
                            ? "Garden health partially unavailable."
                            : validatedHealthyCount === 0 && knownNodes.length > 0
                              ? "No machines healthy."
                              : "Everything's growing."}
            </span>
            {nextSetup && <span> Next: {nextSetup}.</span>}
          </strong>
          {lastObservedTime && !isChecking && (
            <p className="last-checked muted">Telemetry observed at {lastObservedTime}</p>
          )}
          {staleOrMissingNodes.length > 0 && !isChecking && (
            <ul className="stale-nodes-list muted text-sm my-1 space-y-0.5">
              {staleOrMissingNodes.map((k) => {
                const nodeSeen = nodes.find((n) => n.node === k.node);
                const isMissing =
                  !nodeSeen || typeof nodeSeen.last_seen !== "number" || !Number.isFinite(nodeSeen.last_seen);
                return (
                  <li key={k.node}>
                    {machineName(k.node)}:{" "}
                    {isMissing
                      ? "missing telemetry"
                      : `telemetry last seen ${relativeTime(nodeSeen.last_seen)}`}
                  </li>
                );
              })}
            </ul>
          )}
          {isUnavailable && (
            <p role="alert">Unable to load monitoring data. Check hub connection and try again.</p>
          )}
          {isPartial && (
            <p role="status">Some machine telemetry could not be loaded. Showing available data.</p>
          )}
          {machines.isSuccess && !isUnavailable && (
            <p>
              {isPartial ? (
                <span>
                  {readyRecentCount}{" "}
                  {readyRecentCount === 1 ? "machine ready / recent" : "machines ready / recent"}
                </span>
              ) : validatedHealthyCount > 0 ? (
                <span>
                  {validatedHealthyCount}{" "}
                  {validatedHealthyCount === 1 ? "machine healthy" : "machines healthy"}
                </span>
              ) : null}
              {joiningNodes.length > 0 && (
                <span>
                  {(isPartial || validatedHealthyCount > 0) && " · "}
                  {joiningNodes.length} joining
                </span>
              )}
              {actionableNonReadyNodes.length > 0 && (
                <span className="text-danger">
                  {(isPartial || validatedHealthyCount > 0 || joiningNodes.length > 0) && " · "}
                  {actionableNonReadyNodes.length} unavailable
                </span>
              )}
              {tasks.isSuccess && Array.isArray(tasks.data) && (
                <span>
                  {(isPartial ||
                    validatedHealthyCount > 0 ||
                    joiningNodes.length > 0 ||
                    actionableNonReadyNodes.length > 0) &&
                    " · "}
                  {tasks.data.reduce((sum, row) => sum + (row.items?.length ?? 0), 0)} task
                  {tasks.data.reduce((sum, row) => sum + (row.items?.length ?? 0), 0) === 1 ? "" : "s"}
                </span>
              )}
              {tasks.isError && <span className="muted"> · task count unavailable</span>}
            </p>
          )}
          {tasks.isError && (
            <p role="status" className="muted">
              Unable to load task counts from the hub.
            </p>
          )}
        </div>
      </div>
      <section className="needs-section" aria-labelledby="needs-title">
        <div className="section-heading">
          <h2 id="needs-title">Needs you</h2>
          <span className="muted">Most urgent first</span>
        </div>
        <ul className="needs-list card">
          <UpdateNotice />
          {Array.isArray(queue.data) &&
            queue.data.map((row) => (
              <li key={JSON.stringify(row)}>
                <Link to="/approvals">
                  <span className="need-icon approve">
                    <Icon name="approvals" />
                  </span>
                  <div>
                    <strong>
                      {row?.canonical?.operation
                        ? approvalTitle(
                            row.canonical.operation,
                            machineName(row?.canonical?.operation?.node ?? ""),
                          )
                        : "Review this change"}
                    </strong>
                    <p>Review what will change before approving.</p>
                    <small>
                      Approval · {machineName(row?.canonical?.operation?.node ?? "")} · Needs your passkey
                    </small>
                  </div>
                  <span className="need-action primary">Review</span>
                </Link>
              </li>
            ))}
          {unalertedActionableNodes.map((k) => (
            <li key={`unready-${k.node}`}>
              <Link to="/machines" hash={`machine-${encodeURIComponent(k.node)}`}>
                <span className="need-icon">
                  <Icon name="drive" />
                </span>
                <div>
                  <strong>
                    {machineName(k.node)} is {k.state.toLowerCase()}
                  </strong>
                  <p>Check power and network connection for {machineName(k.node)}.</p>
                  <small>Unavailable machine · {machineName(k.node)}</small>
                </div>
                <span className="need-action">Open {machineName(k.node)}</span>
              </Link>
            </li>
          ))}
          {alerts.map((a) => (
            <li key={`${a.node}-${a.workspace}-${a.rule}`}>
              <Link
                to="/machines"
                hash={a.id === null ? `machine-${encodeURIComponent(a.node)}` : `alert-${a.id}`}
              >
                <span className="need-icon">
                  <Icon name="drive" />
                </span>
                <div>
                  <strong>{alertTitle(machineName(a.node), a.rule, a.metrics, a.workspace)}</strong>
                  <p>{alertBody(a.rule, a.workspace, a.lastSeen)}</p>
                  <small>
                    Alert · {machineName(a.node)}
                    {a.workspace ? ` · workspace ‘${a.workspace}’` : ""}
                  </small>
                </div>
                <span className="need-action">Open {machineName(a.node)}</span>
              </Link>
            </li>
          ))}
          {paused.map((p) => (
            <li key={`${p.node}-${p.task}`}>
              <Link to="/machines" hash={`machine-${encodeURIComponent(p.node)}`}>
                <span className="need-icon">
                  <Icon name="pause" />
                </span>
                <div>
                  <strong>{p.task} is paused</strong>
                  <p>Resuming needs your passkey. Existing quotas still apply.</p>
                  <small>Paused task · {machineName(p.node)}</small>
                </div>
                <span className="need-action">Resume</span>
              </Link>
            </li>
          ))}
        </ul>
        {queue.isPending && <p role="status">Checking for changes…</p>}
        {[queue, machines, ...measurements, ...pauses].some((q) => q.error) && (
          <p role="status">Reconnect to the hub to check for more updates.</p>
        )}
        {!totalNeeds && !queue.isPending && <p>No items to show.</p>}
      </section>
      <StartWork onNext={setNextSetup} />
      <div className="today-columns">
        <div>
          <Nodes />
          <a className="welcome-card" href="/machines/#welcome-machine">
            <Icon name="plus" /> Welcome a machine{" "}
            <span>Boot a spare computer from your VegetableOS stick.</span>
          </a>
        </div>
        <ActivityList />
      </div>
    </>
  );
}

export function alertTitle(machine: string, rule: string, metrics: Record<string, number>, workspace = "") {
  switch (rule) {
    case "node_offline":
      return `${machine} stopped reporting`;
    case "on_battery":
      return `${machine} is running on battery${Number.isFinite(metrics.battery_percent) ? ` (${Math.round(metrics.battery_percent ?? 0)}%)` : ""}`;
    case "battery_low":
      return `${machine}’s battery is low${Number.isFinite(metrics.battery_percent) ? ` (${Math.round(metrics.battery_percent ?? 0)}%)` : ""}`;
    case "snapshots_stale":
      return `${machine} has missed routine snapshots`;
    case "memory_pressure":
      return `${machine} is short on memory`;
    case "pool": {
      const value = Math.max(metrics.pool_data_percent ?? 0, metrics.pool_metadata_percent ?? 0);
      return Number.isFinite(value) && value > 0
        ? `${machine}’s workspace disk is ${Math.round(value)}% full`
        : `${machine}’s workspace disk is nearly full`;
    }
    case "spend_near_ceiling":
      return `${machine}’s model spend is near this month’s limit`;
    case "stuck_vm":
      return `Task in ${workspace || "an unknown workspace"} on ${machine} may be stuck`;
    default:
      return `${machine} needs attention`;
  }
}

export function alertBody(rule: string, workspace = "", lastSeen?: number) {
  switch (rule) {
    case "node_offline":
      return `${lastSeen !== undefined && Number.isFinite(lastSeen) ? `Last seen ${new Date(lastSeen * 1000).toLocaleString()}.` : "Last seen time is unavailable."} Check the machine’s power and network connection.`;
    case "on_battery":
      return "Check the charger. Some laptops charge only from their own power adapter.";
    case "battery_low":
      return "This machine will switch off when the battery runs out. Plug in its own charger.";
    case "snapshots_stale":
      return "No snapshot tick has succeeded for at least two hours. Check running operations and the snapshot service.";
    case "memory_pressure":
      return "Memory pressure is high. Check running tasks and available memory.";
    case "pool":
      return "Workspace storage or its metadata is nearly full. Check disk usage and snapshot retention.";
    case "spend_near_ceiling":
      return "Model spend is approaching this month’s limit. Review usage and remaining budget.";
    case "stuck_vm":
      return `Check the task in workspace ‘${workspace || "unknown"}’. Its running VM has not supplied complete measurements for at least five minutes.`;
    default:
      return "Open the machine’s alert history for details.";
  }
}
