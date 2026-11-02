import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Component, type ReactNode, useEffect, useState } from "react";
import { type Assertion, api, type Queue } from "@/lib/api";
import { scrollToHashOnce } from "@/lib/scroll-once";
import { Adoption } from "@/routes/adopt/-adopt";
import { Monitoring } from "@/routes/monitoring/-metrics";
import { ApprovalScreen } from "./approval";
import { Authentication } from "./authentication";
import { Bot } from "./bot";
import { Nodes } from "./nodes";
import { Panic } from "./panic";
import { Button } from "./ui/button";

class QueueCardBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? (
      <p role="alert">Malformed queue item. Refusing to sign this item.</p>
    ) : (
      this.props.children
    );
  }
}
export function Home() {
  const client = useQueryClient();
  const [credentialId, updateCredentialId] = useState(() => {
    try {
      return localStorage.getItem("veg-public-credential-id") ?? "";
    } catch {
      return "";
    }
  });
  const setCredentialId = (id: string) => {
    updateCredentialId(id);
    try {
      localStorage.setItem("veg-public-credential-id", id);
    } catch {
      /* Signing still works when storage is unavailable. */
    }
  };
  const [approvalStatus, setApprovalStatus] = useState("");
  const [node, setNode] = useState("");
  const [name, setName] = useState("");
  const [template, setTemplate] = useState("{}");
  const [error, setError] = useState("");
  const queue = useQuery({
    queryKey: ["approvals"],
    queryFn: api.queue,
    refetchInterval: 30000,
    retry: false,
  });
  useEffect(() => {
    if (queue.data) scrollToHashOnce(/^#approvals-[a-f0-9]{64}$/);
  }, [queue.data]);
  const templates = useQuery({
    queryKey: ["templates", node],
    queryFn: () => api.get("/owner/nodes/{node}/templates", node),
    enabled: !!node,
    retry: false,
  });
  const paused = useQuery({
    queryKey: ["paused-tasks", node],
    queryFn: () => api.get("/owner/nodes/{node}/paused-tasks", node),
    enabled: !!node,
    refetchInterval: 30000,
    retry: false,
  });
  const [preparingTask, setPreparingTask] = useState("");
  async function prepareUnpause(task: string) {
    setError("");
    setPreparingTask(task);
    try {
      await api.post("/owner/nodes/{node}/tasks/{task}/clear-pause", node, task);
      await client.invalidateQueries({ queryKey: ["approvals"] });
      document.getElementById("approvals-title")?.focus();
    } catch (e) {
      setError(String(e));
    } finally {
      setPreparingTask("");
    }
  }
  const rows = Array.isArray(queue.data) ? queue.data : [];
  async function prepare(thaw: boolean) {
    setError("");
    try {
      if (thaw) await api.post("/owner/nodes/{node}/thaw", node);
      else await api.post("/owner/nodes/{node}/templates/{name}", node, name, JSON.parse(template));
      await client.invalidateQueries({ queryKey: ["approvals"] });
      document.getElementById("approvals-title")?.focus();
    } catch (e) {
      setError(String(e));
    }
  }
  return (
    <main>
      <header>
        <p className="eyebrow">VEGETABLEOS / OWNER CONSOLE</p>
        <h1>Canopy</h1>
        <a href="/assistant/">Talk to the assistant</a>
        <p>Your garden. Every change in your hands.</p>
      </header>
      <nav aria-label="Main">
        <a href="#adopt">Machines</a>
        <a href="#approvals">Approvals</a>
        <a href="#bot">Rakazo team</a>
        <a href="#monitoring">Monitoring</a>
        <a href="#templates">Templates & beds</a>
        <a href="#owner">Passkey</a>
      </nav>
      <Nodes />
      <section id="approvals" aria-labelledby="approvals-title">
        <div className="section-heading">
          <h2 id="approvals-title" tabIndex={-1}>
            Approvals & change sets
          </h2>
          <Button variant="outline" onClick={() => queue.refetch()}>
            Refresh queue
          </Button>
        </div>
        <p>Only the canonical action is signed. Each bed makes the final decision.</p>
        {queue.isPending && <p role="status">Loading approvals…</p>}
        {queue.error && (
          <p role="alert">
            Queue unavailable: {String(queue.error)}. Pending actions remain blocked. This API requires a
            provisioned owner session at the proxy.
          </p>
        )}
        {queue.isSuccess && !rows.length && <p>No pending changes. Your garden can keep working.</p>}
        <p role="status">{approvalStatus}</p>
        {rows.map((row) => (
          <QueueCardBoundary key={JSON.stringify(row)}>
            <QueueCard
              row={row}
              credentialId={credentialId}
              onDelivered={setApprovalStatus}
              refresh={() => client.invalidateQueries({ queryKey: ["approvals"] })}
            />
          </QueueCardBoundary>
        ))}
      </section>
      <Adoption credentialId={credentialId} />
      <Bot />
      <Monitoring />
      <section id="templates" aria-labelledby="templates-title">
        <h2 id="templates-title">Templates & beds</h2>
        <p>Prepare a change here, then review and sign it in the queue.</p>
        <label htmlFor="node">Bed identity</label>
        <input id="node" value={node} onChange={(e) => setNode(e.target.value)} autoComplete="off" />
        {templates.error && <p role="alert">Templates unavailable: {String(templates.error)}</p>}
        {templates.data !== undefined && (
          <pre>
            Untrusted hub template listing — review the canonical change before signing.{"\n"}
            {JSON.stringify(templates.data, null, 2)}
          </pre>
        )}
        <h3>Paused tasks</h3>
        <p>Clearing a pause requires a fresh passkey approval. Existing quotas still apply.</p>
        {paused.isFetching && <p role="status">Loading paused tasks…</p>}
        {paused.error && <p role="alert">Paused tasks unavailable: {String(paused.error)}</p>}
        {Array.isArray(paused.data) &&
          paused.data
            .filter((task): task is string => typeof task === "string")
            .map((task) => (
              <div key={task} className="actions">
                <span>{task} — paused</span>
                <Button disabled={!!preparingTask} onClick={() => prepareUnpause(task)}>
                  {preparingTask === task ? "Preparing…" : `Prepare clear pause for ${task}`}
                </Button>
              </div>
            ))}
        <label htmlFor="template-name">Template name</label>
        <input id="template-name" value={name} onChange={(e) => setName(e.target.value)} />
        <label htmlFor="template-body">Complete template (JSON)</label>
        <textarea id="template-body" value={template} onChange={(e) => setTemplate(e.target.value)} />
        <div className="actions">
          <Button disabled={!node || !name} onClick={() => prepare(false)}>
            Prepare template change
          </Button>
          <Button variant="outline" disabled={!node} onClick={() => prepare(true)}>
            Prepare thaw (passkey required)
          </Button>
        </div>
        {error && <p role="alert">{error}</p>}
        <h3>Containment</h3>
        <p>Frost stops work immediately. Thaw is a separate passkey-approved action.</p>
        <div className="actions">
          {node && <Panic node={node} run={() => api.post("/owner/nodes/{node}/panic", node)} />}
          <Panic run={() => api.post("/owner/panic")} />
        </div>
      </section>
      <div id="owner">
        <Authentication credentialId={credentialId} setCredentialId={setCredentialId} />
      </div>
      <footer>Canopy v0 · Offline shell only. Live data and approvals require the hub.</footer>
    </main>
  );
}

function QueueCard({
  row,
  credentialId,
  onDelivered,
  refresh,
}: {
  row: Queue[number];
  credentialId: string;
  onDelivered: (message: string) => void;
  refresh: () => Promise<void>;
}) {
  return (
    <div id={`approvals-${row.canonical.operation.id.map((b) => b.toString(16).padStart(2, "0")).join("")}`}>
      <ApprovalScreen
        pending={row.canonical}
        credentialId={credentialId}
        submit={async (assertion) => {
          const result = await api.approve({
            operation: row.canonical.operation,
            assertion: assertion as Assertion,
          });
          onDelivered(`Approval delivered. Hub node result (untrusted): ${JSON.stringify(result)}`);
          await refresh();
          return result;
        }}
      />
    </div>
  );
}
