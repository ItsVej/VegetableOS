import { useQuery } from "@tanstack/react-query";
import { request } from "@/lib/api";
import { Button } from "./ui/button";
import { useMachineNames } from "./vegetables";
export function LedgerExport() {
  const ledger = useQuery({
    queryKey: ["ledger-export"],
    queryFn: () => request("GET", "/owner/ledgers"),
    enabled: false,
    retry: false,
  });
  return (
    <details>
      <summary>Ledger export</summary>
      <p>Node records are untrusted data.</p>
      <Button onClick={() => ledger.refetch()}>Load ledger JSON</Button>
      {ledger.error && <p role="alert">Ledger unavailable. Reconnect and try again.</p>}
      {ledger.data !== undefined && <pre>{JSON.stringify(ledger.data, null, 2)}</pre>}
    </details>
  );
}
export function TaskList() {
  const tasks = useQuery({
    queryKey: ["tasks"],
    queryFn: () =>
      request("GET", "/owner/tasks") as Promise<
        { node: string; items: { task?: string; template?: string }[] }[]
      >,
    retry: false,
  });
  return (
    <section>
      <h2>Workspaces and tasks</h2>
      <p>Owner-defined task templates. This listing does not report running state.</p>
      {tasks.error && <p role="status">Task listing unavailable.</p>}
      <ul>
        {Array.isArray(tasks.data) &&
          tasks.data.flatMap((n) =>
            (Array.isArray(n.items) ? n.items : []).map((t) => (
              <li key={`${n.node}-${t.task}-${t.template}`}>
                {t.task ?? "Workspace"} · {n.node} · {t.template ?? "Task template"}
              </li>
            )),
          )}
      </ul>
    </section>
  );
}

export function ActivityList() {
  const machineName = useMachineNames();
  const activity = useQuery({
    queryKey: ["completions"],
    queryFn: () =>
      request("GET", "/owner/completions") as Promise<
        { node: string; items: { task?: string; workspace?: string; completed_at?: number }[] }[]
      >,
    retry: false,
    refetchInterval: 30000,
  });
  const rows = Array.isArray(activity.data)
    ? activity.data
        .flatMap((n) =>
          (Array.isArray(n.items) ? n.items : [])
            .filter((t) => typeof t.task === "string" && typeof t.completed_at === "number")
            .map((t) => ({ ...t, node: n.node })),
        )
        .sort((a, b) => (b.completed_at ?? 0) - (a.completed_at ?? 0))
    : [];
  if (!rows.length) return null;
  return (
    <section className="activity-list" aria-labelledby="activity-title">
      <h2 id="activity-title">Recent activity</h2>
      <ul>
        {rows.slice(0, 10).map((r) => (
          <li key={`${r.node}-${r.task}-${r.completed_at}`}>
            <strong>{r.task} completed</strong>
            <p>
              {r.workspace} · {machineName(r.node)}
            </p>
            <small>{relativeTime(r.completed_at ?? 0)}</small>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function relativeTime(seconds: number) {
  const age = Math.max(0, Date.now() / 1000 - seconds);
  if (age < 60) return "just now";
  if (age < 3600) return `${Math.floor(age / 60)} min ago`;
  if (age < 86400) return `${Math.floor(age / 3600)} hours ago`;
  const date = new Date(seconds * 1000);
  const yesterday = new Date();
  yesterday.setDate(yesterday.getDate() - 1);
  return date.toDateString() === yesterday.toDateString()
    ? `Yesterday, ${date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}`
    : date.toLocaleDateString();
}
