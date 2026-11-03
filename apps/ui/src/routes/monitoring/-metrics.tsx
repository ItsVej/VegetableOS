import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useEffect, useState } from "react";
import { request } from "@/lib/api";
import { scrollToHashOnce } from "@/lib/scroll-once";

type Point = { observed_at: number; metrics: Record<string, number> };
type Series = {
  points: Point[];
  workspaces: string[];
  alerts: { id: number; rule: string; workspace: string; observed_at: number }[];
};
const labels: Record<string, string> = {
  cpu_percent: "CPU (%)",
  battery_percent: "Battery (%)",
  on_battery: "Running on battery",
  memory_percent: "Memory (%)",
  memory_psi: "Memory pressure (%)",
  cpu_psi: "CPU pressure (%)",
  io_psi: "I/O pressure (%)",
  disk_percent: "Host disk (%)",
  pool_data_percent: "Pool data (%)",
  pool_metadata_percent: "Pool metadata (%)",
  spend_percent: "Subscription quota (%)",
  cpu_seconds: "CPU time (seconds)",
  memory_bytes: "Memory (bytes)",
  memory_total_bytes: "Memory capacity (bytes)",
  network_received_bytes: "Network received (bytes)",
  network_sent_bytes: "Network sent (bytes)",
  disk_read_bytes: "Disk read (bytes)",
  disk_written_bytes: "Disk written (bytes)",
  metrics_missing: "VM metrics missing (1 = yes)",
};
export function Gauge({ name, points }: { name: string; points: Point[] }) {
  const values = points
    .map((p) => p.metrics[name])
    .filter((v): v is number => v !== undefined && Number.isFinite(v));
  const last = values.at(-1);
  if (last === undefined) return <p>{labels[name] ?? name}: unavailable</p>;
  const max = Math.max(...values);
  const percentage = name.endsWith("percent") || name.endsWith("psi");
  const scale = percentage ? 100 : Math.max(1, max);
  const battery = name === "battery_percent";
  const threshold = battery
    ? 20
    : name.startsWith("pool_")
      ? 80
      : name === "memory_psi"
        ? 10
        : name === "spend_percent"
          ? 90
          : undefined;
  const rounded = (value: number) => value.toLocaleString(undefined, { maximumFractionDigits: 2 });
  const plotted = values
    .map((v, i) => `${(i / Math.max(1, values.length - 1)) * 200},${40 - (v / scale) * 38}`)
    .join(" ");
  return (
    <div
      data-metric={name}
      className={`metric-card${threshold !== undefined && (battery ? last <= threshold : last >= threshold) ? " attention" : ""}`}
    >
      <p>
        {(
          {
            cpu_percent: "CPU",
            memory_percent: "Memory",
            battery_percent: "Battery",
            pool_data_percent: "Disk",
            disk_percent: "Disk",
          } as Record<string, string>
        )[name] ??
          labels[name] ??
          name}{" "}
        <strong>
          {last.toLocaleString(undefined, { maximumFractionDigits: 2 })}
          {percentage ? "%" : ""}
        </strong>
      </p>
      {percentage && (
        <svg className="usage-meter" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true">
          <rect className="meter-track" width="100" height="6" rx="3" />
          <rect className="meter-fill" width={Math.min(100, Math.max(0, last))} height="6" rx="3" />
        </svg>
      )}
      {percentage && (
        <meter
          aria-label={labels[name]}
          min={0}
          max={100}
          low={battery ? 20 : threshold === undefined ? undefined : 0}
          high={battery ? 25 : threshold}
          optimum={battery ? 100 : threshold === undefined ? undefined : 0}
          value={last}
        >
          {last}%
        </meter>
      )}
      <svg
        className="spark"
        role="img"
        aria-label={`${labels[name] ?? name} history: ${values.length} samples; minimum ${rounded(Math.min(...values))}, maximum ${rounded(max)}`}
        viewBox="0 0 200 42"
        width="200"
        height="42"
      >
        <polygon fill="var(--primary-soft)" points={`0,42 ${plotted} 200,42`} />
        <polyline fill="none" stroke="currentColor" strokeWidth="2" points={plotted} />
      </svg>
    </div>
  );
}
export function NodeMetrics({
  node,
  lastSeen,
  name = "Machine",
  children,
}: {
  node: string;
  lastSeen: number;
  name?: string;
  children?: ReactNode;
}) {
  const [workspace, setWorkspace] = useState("");
  const host = useQuery({
    queryKey: ["metrics", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/metrics`) as Promise<Series>,
    refetchInterval: 60_000,
  });
  const vm = useQuery({
    queryKey: ["metrics", node, workspace],
    enabled: !!workspace,
    queryFn: () =>
      request(
        "GET",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}/metrics`,
      ) as Promise<Series>,
    refetchInterval: 60_000,
  });
  const query = workspace ? vm : host;
  useEffect(() => {
    if (query.data) scrollToHashOnce(/^#alert-[1-9][0-9]*$/);
  }, [query.data]);
  const points = query.data?.points ?? [];
  const latest = points.at(-1);
  const stale = Date.now() / 1000 - lastSeen >= 180;
  return (
    <article>
      <h3>Last hour</h3>
      {query.isPending && <p role="status">Loading measurements…</p>}
      {query.error && <p role="alert">Measurements unavailable. Sign in or reconnect to the hub.</p>}
      {!query.isPending && !query.error && !latest && <p>No measurements in the last seven days.</p>}
      {latest && (
        <>
          {stale && <p>Stale values; current usage is unknown.</p>}
          <div className="metrics-grid">
            {Object.keys(latest.metrics)
              .filter((key) =>
                ["cpu_percent", "memory_percent", "pool_data_percent", "disk_percent"].includes(key),
              )
              .map((name) => (
                <Gauge
                  key={name}
                  name={name}
                  points={points.filter((p) => p.observed_at >= Date.now() / 1000 - 3600)}
                />
              ))}
          </div>
        </>
      )}
      {!host.error && !host.isPending && (host.data?.alerts?.length ?? 0) === 0 && (
        <p className="muted">No recorded alerts.</p>
      )}
      <ul className="metric-alerts">
        {host.data?.alerts?.map((a) => (
          <li key={a.id} id={`alert-${a.id}`}>
            {a.rule.startsWith("pool")
              ? `Disk ${host.data?.points.at(-1)?.metrics.pool_data_percent ?? "Unknown"}% full`
              : a.rule.replaceAll("_", " ")}
            {a.workspace && `: ${a.workspace}`} —{" "}
            {new Date(a.observed_at * 1000).toLocaleTimeString([], {
              hour: "2-digit",
              minute: "2-digit",
              hour12: false,
            })}
          </li>
        ))}
      </ul>
      {children ?? (
        <>
          <h3>Running workspaces</h3>
          <ul className="workspace-list">
            {(host.data?.workspaces ?? []).map((workspaceName) => (
              <li key={workspaceName}>{workspaceName}</li>
            ))}
          </ul>
        </>
      )}
      <details>
        <summary>Technical details</summary>
        <p>
          Task listing does not report running state. Resume tasks in Settings → Advanced. Your passkey is
          required.
        </p>
        <p>Machine: {node}. Measurement history (accessible table). Guest measurements are untrusted.</p>
        <label>
          Resource{" "}
          <select value={workspace} onChange={(e) => setWorkspace(e.target.value)}>
            <option value="">Host</option>
            {(host.data?.workspaces ?? []).map((name) => (
              <option key={name} value={name}>
                {name} (untrusted guest metrics)
              </option>
            ))}
          </select>
        </label>

        <table>
          <caption>
            {name} {workspace || "host"} measurements
          </caption>
          <thead>
            <tr>
              <th scope="col">Time</th>
              <th scope="col">Measurements</th>
            </tr>
          </thead>
          <tbody>
            {points.map((p) => (
              <tr key={p.observed_at}>
                <th scope="row">{new Date(p.observed_at * 1000).toLocaleString()}</th>
                <td>
                  {Object.entries(p.metrics)
                    .map(
                      ([key, value]) =>
                        `${labels[key] ?? key}: ${value.toLocaleString(undefined, { maximumFractionDigits: 2 })}`,
                    )
                    .join("; ")}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </article>
  );
}
export function Monitoring() {
  const nodes = useQuery({
    queryKey: ["metric-nodes"],
    queryFn: () => request("GET", "/owner/metrics") as Promise<{ node: string; last_seen: number }[]>,
    refetchInterval: 60_000,
  });
  return (
    <section id="monitoring" aria-labelledby="monitoring-title">
      <h2 id="monitoring-title">Resource monitoring</h2>
      <p>
        Seven days of five-minute samples. Advisory only; guest measurements are untrusted. Network and disk
        totals are cumulative counters.
      </p>
      {nodes.isPending && <p role="status">Loading nodes…</p>}
      {nodes.error && <p role="alert">Monitoring unavailable. Sign in or reconnect to the hub.</p>}
      {!nodes.error && nodes.data?.length === 0 && <p>No node telemetry received yet.</p>}
      {Array.isArray(nodes.data) &&
        nodes.data
          .filter((n) => n && typeof n.node === "string" && Number.isFinite(n.last_seen))
          .map((n) => <NodeMetrics key={n.node} node={n.node} lastSeen={n.last_seen} />)}
    </section>
  );
}
