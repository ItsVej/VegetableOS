import { saveCredentialId } from "@/lib/passkey";
import { Instructions } from "./instructions";
import { StartWork } from "./start-work";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Component, type ReactNode, useEffect, useRef, useState } from "react";
import { type Assertion, api, request, type Queue } from "@/lib/api";
import { scrollToHashOnce } from "@/lib/scroll-once";
import { Adoption } from "@/routes/adopt/-adopt";

import { ApprovalScreen } from "./approval";
import { Authentication } from "./authentication";
import { Bot } from "./bot";
import { Nodes } from "./nodes";
import { Notifications } from "./notifications";
import { Panic } from "./panic";
import { LedgerExport } from "./records";
import { Icon } from "./shell";
import { Updates } from "./updates";
import { Today } from "./today";
import { Button } from "./ui/button";
import { approvalTitle, useMachineNames } from "./vegetables";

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
const operationId = (row: Queue[number]) =>
  row?.canonical?.operation?.id.map((b) => b.toString(16).padStart(2, "0")).join("");
// Malformed rows have no operation id; they still open so the owner sees why signing is refused.
const rowKey = (row: Queue[number]) => operationId(row) ?? `malformed:${JSON.stringify(row)}`;
export function Home({ area = "today" }: { area?: "today" | "approvals" | "machines" | "settings" }) {
  const client = useQueryClient();
  const [now, setNow] = useState(Date.now);
  const [dismissed, setDismissed] = useState<string[]>([]);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const machineName = useMachineNames();
  const [credentialId, updateCredentialId] = useState(() => {
    try {
      return localStorage.getItem("veg-public-credential-id") ?? "";
    } catch {
      return "";
    }
  });
  const setCredentialId = (id: string) => {
    updateCredentialId(id);
    saveCredentialId(id);
  };
  const [approvalStatus, setApprovalStatus] = useState("");
  const [selectedApproval, setSelectedApproval] = useState<string | null>(null);
  const [node, setNode] = useState("");
  const [name, setName] = useState("");
  const [template, setTemplate] = useState("{}");
  const [error, setError] = useState("");
  const queue = useQuery({
    queryKey: ["approvals"],
    queryFn: api.queue,
    refetchInterval: 30000,
    retry: false,
    enabled: area === "approvals",
  });
  const navigatedHash = useRef<string | null>(location.hash);
  useEffect(() => {
    const selectHash = () => {
      navigatedHash.current = location.hash;
      applyHash();
    };
    const applyHash = () => {
      if (!Array.isArray(queue.data) || navigatedHash.current === null) return;
      const hash = navigatedHash.current;
      navigatedHash.current = null;
      if (/^#approvals-[a-f0-9]{64}$/.test(hash)) {
        setSelectedApproval(
          queue.data.find((row) => operationId(row) === hash.slice(11)) ? hash.slice(11) : null,
        );
        scrollToHashOnce(/^#approvals-[a-f0-9]{64}$/);
      }
    };
    applyHash();
    if (queue.data && selectedApproval && !queue.data.some((row) => rowKey(row) === selectedApproval))
      setSelectedApproval(null);
    window.addEventListener("hashchange", selectHash);
    return () => window.removeEventListener("hashchange", selectHash);
  }, [queue.data, selectedApproval]);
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
      setApprovalStatus("Ready to review in Approvals.");
    } catch (e) {
      setError(String(e));
    } finally {
      setPreparingTask("");
    }
  }
  const rows = Array.isArray(queue.data) ? queue.data.filter((row) => !dismissed.includes(rowKey(row))) : [];
  async function prepare(thaw: boolean) {
    setError("");
    try {
      if (thaw) await api.post("/owner/nodes/{node}/thaw", node);
      else await api.post("/owner/nodes/{node}/templates/{name}", node, name, JSON.parse(template));
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setApprovalStatus("Ready to review in Approvals.");
    } catch (e) {
      setError(String(e));
    }
  }
  const TemplateContainer = area === "settings" ? "details" : "section";
  return (
    <main className={area === "settings" ? "settings-page" : undefined}>
      {area === "today" && <Today />}
      {area === "machines" && (
        <>
          <header className="fleet-header">
            <h1>Garden</h1>
            <Button
              variant="outline"
              onClick={() =>
                document.getElementById("welcome-machine")?.scrollIntoView({ behavior: "smooth" })
              }
            >
              <Icon name="plus" />
              Welcome a machine
            </Button>
          </header>
          <StartWork compact />
          <Nodes
            fleetView
            welcome={
              <section id="welcome-machine" className="card welcome-machine">
                <Adoption credentialId={credentialId} />
              </section>
            }
          />
        </>
      )}
      {area === "approvals" && (
        <section id="approvals" aria-labelledby="approvals-title">
          <div className="section-heading">
            <h1 id="approvals-title" tabIndex={-1}>
              Approvals
            </h1>
          </div>
          <p>Review what will change. Each machine checks your passkey before acting.</p>
          {queue.isPending && <p role="status">Loading approvals…</p>}
          {queue.error && (
            <p role="alert">
              Queue unavailable: {String(queue.error)}. Pending actions remain blocked. Sign in again or
              reconnect to the hub.
            </p>
          )}
          {queue.isSuccess && !rows.length && <p>No pending changes. Your garden can keep working.</p>}
          <p role="status">{approvalStatus}</p>
          {selectedApproval !== null && rows.length > 0 && (
            <Button
              className="mobile-approval-back"
              variant="outline"
              onClick={() => setSelectedApproval(null)}
            >
              ← All approvals
            </Button>
          )}
          <div className={`approval-layout ${rows.length && selectedApproval !== null ? "has-detail" : ""}`}>
            {rows.length > 0 && (
              <nav className="approval-list" aria-label="Pending changes">
                <p className="list-label">Requests {rows.length}</p>
                {rows.map((row) => (
                  <Button
                    key={JSON.stringify(row)}
                    variant="outline"
                    aria-pressed={rowKey(row) === selectedApproval}
                    onClick={() => setSelectedApproval(rowKey(row))}
                  >
                    <span>
                      <strong>
                        {row?.canonical?.operation
                          ? approvalTitle(row.canonical.operation, machineName(row.canonical.operation.node))
                          : "Change from hub"}
                      </strong>
                      <small>
                        {row?.canonical?.operation?.node === "batch"
                          ? "Selected machines"
                          : machineName(row?.canonical?.operation?.node ?? "")}{" "}
                        ·{" "}
                        <span className="state-pill">
                          {row?.expired || (row?.canonical?.operation?.expires ?? Infinity) * 1000 <= now
                            ? "Expired"
                            : !row?.canonical?.operation?.expires
                              ? "Pending"
                              : `Pending · ${approvalTimeLeft(row.canonical.operation.expires, now)}`}
                        </span>
                      </small>
                    </span>
                  </Button>
                ))}
              </nav>
            )}
            {rows
              .filter((row) => selectedApproval !== null && rowKey(row) === selectedApproval)
              .map((row) => (
                <QueueCardBoundary key={rowKey(row)}>
                  <QueueCard
                    row={row}
                    expired={row?.expired || (row?.canonical?.operation?.expires ?? Infinity) * 1000 <= now}
                    dismiss={() => {
                      setDismissed((old) => [...old, rowKey(row)]);
                      setSelectedApproval(null);
                    }}
                    machineNames={machineName}
                    machineDisplayName={machineName(row?.canonical?.operation?.node ?? "")}
                    credentialId={credentialId}
                    onDelivered={(message) => {
                      setApprovalStatus(message);
                    }}
                    refresh={() => client.invalidateQueries({ queryKey: ["approvals"] })}
                  />
                </QueueCardBoundary>
              ))}
          </div>
        </section>
      )}
      {area === "settings" && (
        <>
          <header>
            <h1>Settings</h1>
            <p className="subtitle">Your garden, your way.</p>
          </header>
          <section>
            <h2>Passkey</h2>
            <p>Every approval needs your passkey. Your machines verify it themselves.</p>
          </section>
          <Instructions />
          <Updates />
          <Notifications />
          <Bot />
        </>
      )}
      {area === "settings" && (
        <TemplateContainer id="templates" aria-labelledby="templates-title">
          {area === "settings" && <summary>Advanced · Templates, recovery and passkeys</summary>}
          <h2 id="templates-title">Task templates and recovery</h2>
          <p>
            Prepare a change here, then <a href="/approvals">review and sign it in Approvals</a>.
          </p>
          <p role="status">{approvalStatus}</p>
          <label htmlFor="node">Machine identity</label>
          <input id="node" value={node} onChange={(e) => setNode(e.target.value)} autoComplete="off" />
          {templates.error && <p role="alert">Templates unavailable: {String(templates.error)}</p>}
          {templates.data !== undefined && (
            <pre>
              Template listing from the hub — review every field before signing.{"\n"}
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
          {area === "settings" && (
            <>
              <label htmlFor="template-name">Template name</label>
              <input id="template-name" value={name} onChange={(e) => setName(e.target.value)} />
              <label htmlFor="template-body">Complete template (JSON)</label>
              <textarea id="template-body" value={template} onChange={(e) => setTemplate(e.target.value)} />
              <div className="actions">
                <Button disabled={!node || !name} onClick={() => prepare(false)}>
                  Prepare template change
                </Button>
              </div>
            </>
          )}
          <div className="actions">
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
          <p>
            Restore brings back the local disk only. It cannot undo pushes, messages or spend. Review any
            prepared restore in Approvals.
          </p>
          <LedgerExport />
          <div id="owner">
            <Authentication credentialId={credentialId} setCredentialId={setCredentialId} />
          </div>
        </TemplateContainer>
      )}
    </main>
  );
}

function QueueCard({
  row,
  expired,
  dismiss,
  machineDisplayName,
  machineNames,
  credentialId,
  onDelivered,
  refresh,
}: {
  row: Queue[number];
  expired: boolean;
  dismiss: () => void;
  machineDisplayName: string;
  machineNames: (node: string) => string;
  credentialId: string;
  onDelivered: (message: string) => void;
  refresh: () => Promise<void>;
}) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [signing, setSigning] = useState(false);
  const [done, setDone] = useState(false);
  const op = row.canonical.operation;
  const canRecreate = ["workspace-create", "model-route", "template-edit"].includes(op.kind);
  async function recreate() {
    setBusy(true);
    setError("");
    try {
      const base = `/owner/nodes/${encodeURIComponent(op.node)}`;
      if (op.kind === "workspace-create")
        await request("POST", `${base}/workspaces`, JSON.parse(op.parameters.workspace ?? "null"));
      else if (op.kind === "model-route") await request("POST", `${base}/model-route`);
      else
        await request(
          "POST",
          `${base}/templates/${encodeURIComponent(op.target)}`,
          JSON.parse(op.parameters.template ?? "null"),
        );
      await refresh();
      dismiss();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  if (expired && !signing && !done)
    return (
      <section aria-label="Expired approval">
        <h2>Expired</h2>
        <p>This request can no longer be approved.</p>
        {canRecreate && (
          <Button disabled={busy} onClick={recreate}>
            {busy ? "Preparing…" : "Create again"}
          </Button>
        )}
        <Button variant="outline" onClick={dismiss}>
          Dismiss
        </Button>
        {error && <p role="alert">{error}</p>}
      </section>
    );
  return (
    <div id={`approvals-${row.canonical.operation.id.map((b) => b.toString(16).padStart(2, "0")).join("")}`}>
      <ApprovalScreen
        onBusyChange={setSigning}
        onDismiss={dismiss}
        pending={row.canonical}
        machineDisplayName={machineDisplayName}
        machineNames={machineNames}
        credentialId={credentialId}
        submit={async (assertion) => {
          const result = await api.approve({
            operation: row.canonical.operation,
            assertion: assertion as Assertion,
          });
          setDone(true);
          onDelivered(`Approval delivered. Hub node result (untrusted): ${JSON.stringify(result)}`);
          await refresh();
          return result;
        }}
      />
    </div>
  );
}

export function approvalTimeLeft(expires: number, now: number): string {
  const seconds = Math.max(0, Math.ceil(expires - now / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} left`;
}
