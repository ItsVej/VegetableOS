import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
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
  const threshold = name.startsWith("pool_")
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
    <div className="metric-card">
      <p>
        {labels[name] ?? name}:{" "}
        <strong>{last.toLocaleString(undefined, { maximumFractionDigits: 2 })}</strong>
      </p>
      {percentage && (
        <meter
          aria-label={labels[name]}
          min={0}
          max={100}
          low={threshold === undefined ? undefined : 0}
          high={threshold}
          optimum={threshold === undefined ? undefined : 0}
          value={last}
        >
          {last}%
        </meter>
      )}
      <svg
        role="img"
        aria-label={`${labels[name] ?? name} history: ${values.length} samples; minimum ${rounded(Math.min(...values))}, maximum ${rounded(max)}`}
        viewBox="0 0 200 42"
        width="200"
        height="42"
      >
        <polyline fill="none" stroke="currentColor" strokeWidth="2" points={plotted} />
      </svg>
    </div>
  );
}
function NodeMetrics({ node, lastSeen }: { node: string; lastSeen: number }) {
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
      <h3>
        {node} — {stale ? "Offline or stale" : "Reporting"}
      </h3>
      <p>Last received: {new Date(lastSeen * 1000).toLocaleString()}</p>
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
      {query.isPending && <p role="status">Loading measurements…</p>}
      {query.error && <p role="alert">Measurements unavailable. Sign in or reconnect to the hub.</p>}
      {!query.isPending && !query.error && !latest && <p>No measurements in the last seven days.</p>}
      {latest && (
        <>
          <p>
            Selected sample: {new Date(latest.observed_at * 1000).toLocaleString()}.{" "}
            {stale && "Stale values; current usage is unknown."}
          </p>
          <div className="metrics-grid">
            {Object.keys(latest.metrics).map((name) => (
              <Gauge key={name} name={name} points={points} />
            ))}
          </div>
        </>
      )}
      <h4>Recorded alerts</h4>
      {!host.error && !host.isPending && (host.data?.alerts?.length ?? 0) === 0 && <p>No recorded alerts.</p>}
      <ul>
        {host.data?.alerts?.map((a) => (
          <li key={a.id} id={`alert-${a.id}`}>
            {a.rule.replaceAll("_", " ")}
            {a.workspace && `: ${a.workspace}`} — {new Date(a.observed_at * 1000).toLocaleString()}
          </li>
        ))}
      </ul>
      <details>
        <summary>Measurement history (accessible table)</summary>
        <table>
          <caption>
            {node} {workspace || "host"} measurements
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
