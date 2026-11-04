import { useMachines } from "@/lib/machines";
import { useState } from "react";
import { StartWork } from "./start-work";
import { UpdateNotice } from "./updates";
import { useQueries, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { api, request } from "@/lib/api";
import { Nodes } from "./nodes";
import { ActivityList } from "./records";
import { Icon } from "./shell";
import { approvalTitle, useMachineNames } from "./vegetables";

type Node = { node: string; last_seen: number };
type Measurements = {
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
  return (
    <>
      <header>
        <h1>Good {hour < 12 ? "morning" : hour < 18 ? "afternoon" : "evening"}.</h1>
      </header>
      <div className="status-sentence">
        <span className="status-dot" aria-hidden="true" />
        <div>
          <strong>
            {fleetPaused
              ? "Hub reports agents stopped."
              : alerts.length + paused.length + pending > 0
                ? `${alerts.length + paused.length + pending} ${alerts.length + paused.length + pending === 1 ? "thing needs" : "things need"} you.`
                : "Everything's growing."}
            {nextSetup && ` Next: ${nextSetup}.`}
          </strong>
          {machines.isSuccess && (
            <p>
              {
                nodes.filter(
                  (n) =>
                    Date.now() / 1000 - n.last_seen < 180 &&
                    Array.isArray(fleet.data) &&
                    fleet.data.some((m) => m.node === n.node && /^ready$/i.test(m.state)),
                ).length
              }{" "}
              machines healthy
              {Array.isArray(tasks.data) &&
                ` · ${tasks.data.reduce((sum, row) => sum + (row.items?.length ?? 0), 0)} task${tasks.data.reduce((sum, row) => sum + (row.items?.length ?? 0), 0) === 1 ? "" : "s"}`}
            </p>
          )}
        </div>
      </div>
      <StartWork onNext={setNextSetup} />
      <div className="today-columns">
        <div>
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
            {!pending && !alerts.length && !paused.length && !queue.isPending && <p>No items to show.</p>}
          </section>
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
