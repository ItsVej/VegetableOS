import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { Component, type ReactNode, useEffect, useRef, useState } from "react";
import { type Assertion, api, type Queue, request } from "@/lib/api";
import { useMachines } from "@/lib/machines";
import { saveCredentialId } from "@/lib/passkey";
import { scrollToHashOnce } from "@/lib/scroll-once";
import { TEMPLATE_NAME_RULE, validateTemplateName } from "@/lib/template-name";
import { getUnknownOutcomeAdvisory } from "@/lib/unknown-advisory";
import { Adoption } from "@/routes/adopt/-adopt";
import { ApprovalScreen, affectedResourceLink } from "./approval";
import { Authentication } from "./authentication";
import { Bot } from "./bot";
import { Instructions } from "./instructions";
import { Nodes } from "./nodes";
import { Notifications } from "./notifications";
import { Panic } from "./panic";
import { LedgerExport } from "./records";
import { Icon } from "./shell";
import { StartWork } from "./start-work";
import { Today } from "./today";
import { Button } from "./ui/button";
import { Updates } from "./updates";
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
export function approvalQueueStatus(row: Queue[number], now: number): string {
  const op = row?.canonical?.operation;
  if (op) {
    const advisory = getUnknownOutcomeAdvisory(
      op.id.map((byte) => byte.toString(16).padStart(2, "0")).join(""),
      row.canonical.digest,
      op.node,
    );
    if (advisory.advisory?.acknowledgedAt) return "Checked by you · result unconfirmed";
    if (advisory.advisory || advisory.corrupt) return "Result unconfirmed";
  }
  if (row?.expired || (op?.expires ?? Infinity) * 1000 <= now) return "Expired";
  return op?.expires ? `Pending · ${approvalTimeLeft(op.expires, now)}` : "Pending";
}
export function Home({ area = "today" }: { area?: "today" | "approvals" | "machines" | "settings" }) {
  const client = useQueryClient();
  const [now, setNow] = useState(Date.now);
  const [dismissed, setDismissed] = useState<string[]>([]);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const machineName = useMachineNames();
  const machines = useMachines();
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
  const [approvalDiagnostics, setApprovalDiagnostics] = useState<string | null>(null);
  const [approvalLink, setApprovalLink] = useState<{ href: string; label: string } | null>(null);
  const [selectedApproval, setSelectedApproval] = useState<string | null>(null);
  const [node, setNode] = useState("");
  const [name, setName] = useState("");
  const [nameTouched, setNameTouched] = useState(false);
  const nameValidation = validateTemplateName(name);
  const nameError = (nameTouched || name.length > 0) && !nameValidation.valid ? nameValidation.error : null;
  const [templateWorkspace, setTemplateWorkspace] = useState("");
  const [template, setTemplate] = useState('{\n  "workspace": ""\n}');
  const [error, setError] = useState("");
  const nodeWorkspaces = useQuery({
    queryKey: ["start-work", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`),
    enabled: !!node,
    retry: false,
  });
  const availableWorkspaces: string[] = Array.isArray(
    (nodeWorkspaces.data as { workspaces?: { name: string }[] })?.workspaces,
  )
    ? (nodeWorkspaces.data as { workspaces: { name: string }[] }).workspaces.map((w) => w.name)
    : [];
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
  const rows = Array.isArray(queue.data) ? queue.data.filter((row) => !dismissed.includes(rowKey(row))) : [];
  const detailBackRef = useRef<HTMLButtonElement>(null);
  const detailRef = useRef<HTMLElement>(null);
  const lastSelectedTriggerRef = useRef<HTMLButtonElement | null>(null);
  const previousSelection = useRef<string | null | undefined>(undefined);
  const triggerRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const lastSelectedIndexRef = useRef<number>(-1);

  useEffect(() => {
    if (previousSelection.current === selectedApproval) return;
    previousSelection.current = selectedApproval;
    if (selectedApproval !== null) {
      detailRef.current?.focus();
    } else if (lastSelectedTriggerRef.current?.isConnected) {
      lastSelectedTriggerRef.current.focus();
    } else if (area === "approvals") {
      // Row was removed (dismissed or delivered) - focus next remaining row or stable heading/status
      if (rows.length > 0) {
        const nextIdx = Math.min(Math.max(0, lastSelectedIndexRef.current), rows.length - 1);
        const nextRow = rows[nextIdx];
        if (nextRow) {
          const nextKey = rowKey(nextRow);
          const nextEl = triggerRefs.current.get(nextKey);
          if (nextEl?.isConnected) {
            nextEl.focus();
            return;
          }
        }
      }
      const emptyEl =
        document.getElementById("approvals-empty-status") || document.getElementById("approvals-title");
      emptyEl?.focus();
    }
  }, [selectedApproval, rows, area]);

  useEffect(() => {
    if (Array.isArray(machines.data) && machines.data.length === 1 && !node) {
      setNode(machines.data[0]?.node ?? "");
    }
  }, [machines.data, node]);

  useEffect(() => {
    if (availableWorkspaces.length === 1 && !templateWorkspace) {
      setTemplateWorkspace(availableWorkspaces[0] ?? "");
      setTemplate(JSON.stringify({ workspace: availableWorkspaces[0] }, null, 2));
    }
  }, [availableWorkspaces, templateWorkspace]);

  useEffect(() => {
    if (area !== "settings") return;
    if (typeof window !== "undefined") {
      const hash = window.location.hash;
      if (hash === "#templates" || hash === "#template-builder") {
        const target = document.getElementById("template-name") || document.getElementById("templates");
        target?.scrollIntoView({ behavior: "smooth" });
        target?.focus();
      } else if (hash === "#advanced-recovery" || hash === "#owner") {
        const details = document.getElementById("advanced-recovery") as HTMLDetailsElement | null;
        if (details) details.open = true;
        const target = document.getElementById(hash.slice(1));
        target?.scrollIntoView({ behavior: "smooth" });
        target?.focus();
      }
    }
  }, [area]);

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
  const [busy, setBusy] = useState(false);
  async function prepare(thaw: boolean) {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      if (thaw) {
        await api.post("/owner/nodes/{node}/thaw", node);
      } else {
        const validation = validateTemplateName(name);
        if (!validation.valid) {
          throw new Error(validation.error || TEMPLATE_NAME_RULE);
        }
        const canonicalName = name;
        if (!nodeWorkspaces.isSuccess) {
          throw new Error(
            "Workspace listing unavailable for this machine. Cannot verify workspace existence.",
          );
        }
        if (availableWorkspaces.length === 0) {
          throw new Error(
            "No workspaces exist on this machine. Create a workspace first before preparing a template.",
          );
        }
        let parsed: unknown;
        try {
          parsed = JSON.parse(template);
        } catch {
          throw new Error(
            'Template JSON is invalid. It must be valid JSON matching {"workspace": "workspace-name"}.',
          );
        }
        if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
          throw new Error('Template must be a JSON object matching {"workspace": "workspace-name"}.');
        }
        const keys = Object.keys(parsed);
        if (keys.length !== 1 || keys[0] !== "workspace") {
          throw new Error("Template must contain only the 'workspace' field.");
        }
        const ws = (parsed as { workspace: unknown }).workspace;
        if (typeof ws !== "string" || !ws.trim()) {
          throw new Error("Template must specify a non-empty string workspace name.");
        }
        const canonicalWs = ws.trim();
        if (!availableWorkspaces.includes(canonicalWs)) {
          throw new Error(
            `Workspace "${canonicalWs}" does not exist on ${machineName(node)}. Select an existing workspace.`,
          );
        }
        await api.post("/owner/nodes/{node}/templates/{name}", node, canonicalName, {
          workspace: canonicalWs,
        });
      }
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setApprovalStatus("Ready to review in Approvals.");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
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
          {queue.isSuccess && !rows.length && (
            <p id="approvals-empty-status" tabIndex={-1}>
              No pending changes. Your garden can keep working.
            </p>
          )}
          {approvalStatus && (
            <div role="status" className="delivery-status">
              <p>
                {approvalStatus}
                {approvalLink && (
                  <>
                    {" "}
                    <a href={approvalLink.href} className="underline font-medium">
                      {approvalLink.label} &rarr;
                    </a>
                  </>
                )}
              </p>
              {approvalDiagnostics && (
                <details className="delivery-diagnostics">
                  <summary>Delivery diagnostics</summary>
                  <pre>{approvalDiagnostics}</pre>
                </details>
              )}
            </div>
          )}
          {selectedApproval !== null && rows.length > 0 && (
            <Button
              ref={detailBackRef}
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
                    ref={(el) => {
                      if (el) triggerRefs.current.set(rowKey(row), el);
                      else triggerRefs.current.delete(rowKey(row));
                    }}
                    variant="outline"
                    aria-pressed={rowKey(row) === selectedApproval}
                    onClick={(e) => {
                      lastSelectedTriggerRef.current = e.currentTarget;
                      lastSelectedIndexRef.current = rows.findIndex((r) => rowKey(r) === rowKey(row));
                      setSelectedApproval(rowKey(row));
                    }}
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
                        · <span className="state-pill">{approvalQueueStatus(row, now)}</span>
                      </small>
                    </span>
                  </Button>
                ))}
              </nav>
            )}
            {rows
              .filter((row) => selectedApproval !== null && rowKey(row) === selectedApproval)
              .map((row) => (
                <section key={rowKey(row)} ref={detailRef} tabIndex={-1} aria-label="Selected approval">
                  <QueueCardBoundary>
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
                      onDelivered={(message, diagnostics, link) => {
                        setApprovalStatus(message);
                        setApprovalDiagnostics(diagnostics ?? null);
                        setApprovalLink(link ?? null);
                      }}
                      refresh={() => client.invalidateQueries({ queryKey: ["approvals"] })}
                    />
                  </QueueCardBoundary>
                </section>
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
          <ConnectionsOverview />
          <Instructions />
          <Updates />
          <Notifications />
          <Bot />

          <section id="templates" className="card template-builder" aria-labelledby="templates-title">
            <h2 id="templates-title">Task templates</h2>
            <p>
              Task templates map a task name to its bounded workspace VM. Starting a task powers on the chosen
              workspace VM under this template. You give work to the assistant inside that workspace using a
              supported client (such as T3 Code or your connected client). Every template change requires
              passkey approval. Prepare a change here, then{" "}
              <a href="/approvals">review and sign it in Approvals</a>.
            </p>
            {approvalStatus && (
              <div role="status" className="delivery-status">
                <p>
                  {approvalStatus}
                  {approvalLink && (
                    <>
                      {" "}
                      <a href={approvalLink.href} className="underline font-medium">
                        {approvalLink.label} &rarr;
                      </a>
                    </>
                  )}
                </p>
                {approvalDiagnostics && (
                  <details className="delivery-diagnostics">
                    <summary>Delivery diagnostics</summary>
                    <pre>{approvalDiagnostics}</pre>
                  </details>
                )}
              </div>
            )}
            <label htmlFor="node">Machine identity</label>
            <select
              id="node"
              value={node}
              disabled={busy}
              onChange={(e) => {
                setNode(e.target.value);
                setTemplateWorkspace("");
              }}
            >
              {!node && <option value="">Select a machine</option>}
              {Array.isArray(machines.data) &&
                machines.data.map((m) => (
                  <option key={m.node} value={m.node}>
                    {machineName(m.node)} ({m.node})
                  </option>
                ))}
              {node && !(Array.isArray(machines.data) && machines.data.some((m) => m.node === node)) && (
                <option key={node} value={node}>
                  {machineName(node)} ({node})
                </option>
              )}
            </select>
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
                    <Button disabled={busy || !!preparingTask} onClick={() => prepareUnpause(task)}>
                      {preparingTask === task ? "Preparing…" : `Prepare clear pause for ${task}`}
                    </Button>
                  </div>
                ))}
            <div className="template-builder-form">
              <h3>Create or update a template</h3>
              <label htmlFor="template-name">Template name</label>
              <input
                id="template-name"
                placeholder="e.g. backend-dev"
                value={name}
                disabled={busy}
                maxLength={40}
                aria-describedby={`template-name-rule${nameError ? " template-name-error" : ""}`}
                aria-invalid={Boolean(nameError)}
                onBlur={() => setNameTouched(true)}
                onChange={(e) => {
                  setName(e.target.value);
                  setNameTouched(true);
                }}
              />
              <small id="template-name-rule" className="muted">
                {TEMPLATE_NAME_RULE}
              </small>
              {nameError && (
                <p
                  id="template-name-error"
                  role="alert"
                  className="text-xs text-destructive mt-1 font-medium"
                >
                  {nameError}
                </p>
              )}
              <label htmlFor="template-workspace">Workspace</label>
              <select
                id="template-workspace"
                value={templateWorkspace}
                disabled={
                  busy ||
                  !node ||
                  nodeWorkspaces.isPending ||
                  !nodeWorkspaces.isSuccess ||
                  availableWorkspaces.length === 0
                }
                onChange={(e) => {
                  const ws = e.target.value;
                  setTemplateWorkspace(ws);
                  setTemplate(JSON.stringify({ workspace: ws }, null, 2));
                }}
              >
                {!node && <option value="">Select a machine first</option>}
                {node && nodeWorkspaces.isPending && <option value="">Loading workspaces…</option>}
                {node && nodeWorkspaces.isError && <option value="">Failed to load workspaces</option>}
                {node && nodeWorkspaces.isSuccess && availableWorkspaces.length === 0 && (
                  <option value="">No workspaces found on this machine</option>
                )}
                {node && nodeWorkspaces.isSuccess && availableWorkspaces.length > 1 && (
                  <option value="">Select an existing workspace</option>
                )}
                {node &&
                  nodeWorkspaces.isSuccess &&
                  availableWorkspaces.map((w) => (
                    <option key={w} value={w}>
                      {w}
                    </option>
                  ))}
              </select>
              {node &&
                nodeWorkspaces.isSuccess &&
                templateWorkspace &&
                !availableWorkspaces.includes(templateWorkspace) && (
                  <div
                    role="alert"
                    className="template-recovery-note mt-2 p-2 rounded border border-amber-500/40 bg-amber-500/10 text-sm"
                  >
                    <p>
                      <strong>Workspace not available:</strong> Workspace &ldquo;{templateWorkspace}&rdquo;
                      does not exist on {machineName(node)}.
                    </p>
                    <p className="mt-1">
                      To recover, recreate workspace &ldquo;{templateWorkspace}&rdquo; on {machineName(node)},
                      or select an existing workspace above to update this template.
                    </p>
                  </div>
                )}
              <details className="advanced-template-json">
                <summary>Advanced · Custom template JSON</summary>
                <label htmlFor="template-body">Complete template (JSON)</label>
                <p className="muted">
                  Enforced schema: <code>{`{"workspace": "workspace-name"}`}</code>.
                </p>
                <textarea
                  id="template-body"
                  value={template}
                  disabled={busy}
                  onChange={(e) => {
                    const val = e.target.value;
                    setTemplate(val);
                    try {
                      const parsed = JSON.parse(val);
                      if (
                        parsed &&
                        typeof parsed === "object" &&
                        !Array.isArray(parsed) &&
                        Object.keys(parsed).length === 1 &&
                        typeof (parsed as { workspace?: unknown }).workspace === "string"
                      ) {
                        const ws = (parsed as { workspace: string }).workspace;
                        if (availableWorkspaces.includes(ws)) {
                          setTemplateWorkspace(ws);
                        }
                      }
                    } catch {}
                  }}
                />
              </details>
              <div className="actions">
                <Button
                  disabled={
                    busy ||
                    !node ||
                    !nameValidation.valid ||
                    !templateWorkspace ||
                    !nodeWorkspaces.isSuccess ||
                    !availableWorkspaces.includes(templateWorkspace)
                  }
                  onClick={() => prepare(false)}
                >
                  {busy ? "Preparing…" : "Prepare template change"}
                </Button>
              </div>
              {(!node ||
                !nameValidation.valid ||
                !templateWorkspace ||
                !nodeWorkspaces.isSuccess ||
                !availableWorkspaces.includes(templateWorkspace)) && (
                <p className="text-xs text-muted-foreground mt-1" role="status">
                  {!node
                    ? "Select a machine first."
                    : !name
                      ? "Enter a template name to prepare a template change."
                      : !nameValidation.valid
                        ? `Cannot prepare: ${nameValidation.error}`
                        : !nodeWorkspaces.isSuccess
                          ? "Workspace listing unavailable for this machine."
                          : !templateWorkspace
                            ? "Select a workspace to link to this template."
                            : !availableWorkspaces.includes(templateWorkspace)
                              ? "Selected workspace is not available on this machine."
                              : null}
                </p>
              )}
            </div>
            {error && <p role="alert">{error}</p>}
          </section>

          <details id="advanced-recovery" className="card advanced-recovery">
            <summary id="advanced-recovery-title">Advanced · Templates, recovery and passkeys</summary>
            <div className="actions" style={{ marginTop: "1rem" }}>
              <Button variant="outline" disabled={busy || !node} onClick={() => prepare(true)}>
                Prepare thaw (passkey required)
              </Button>
            </div>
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
          </details>
        </>
      )}
    </main>
  );
}

function ConnectionsOverview() {
  const machines = useMachines();
  const rows = Array.isArray(machines.data) ? machines.data.filter((m) => m?.node) : [];
  const connections = useQueries({
    queries: rows.map((m) => ({
      queryKey: ["start-work", m.node],
      queryFn: () =>
        request("GET", `/owner/nodes/${encodeURIComponent(m.node)}/start-work`) as Promise<{
          chatgpt?: { state: string; reason?: string };
          github?: { state: string; reason?: string };
          t3?: { state: string; reason?: string };
        }>,
      retry: false,
      refetchInterval: 30_000,
      refetchIntervalInBackground: false,
    })),
  });
  function status(service: "chatgpt" | "github" | "t3") {
    if (machines.isError) return "Status unavailable";
    if (machines.isPending) return "Checking…";
    if (!rows.length) return "No machines connected";
    if (connections.every((q) => q.isPending)) return "Checking…";
    if (connections.every((q) => q.isError)) return "Status unavailable";
    return connections
      .map((q, i) => {
        const machineLabel = rows[i]?.name || rows[i]?.node || "Machine";
        if (q.isPending) return `${machineLabel}: Checking…`;
        if (q.isError) return `${machineLabel}: Offline / unavailable`;
        const state = q.data?.[service]?.state;
        const stateLabel =
          service === "t3"
            ? state === "done"
              ? "Ready to connect"
              : state === "in progress"
                ? "Desktop setup required"
                : state
                  ? "Create a workspace first"
                  : "Status unknown"
            : state === "done"
              ? "Configured"
              : state === "in progress"
                ? "Setup in progress"
                : state
                  ? "Needs setup"
                  : "Unknown";
        return `${machineLabel}: ${stateLabel}`;
      })
      .join(" · ");
  }
  function details(service: "chatgpt" | "github" | "t3") {
    return connections.map((query, i) => (
      <div key={rows[i]?.node} className="connection-check text-sm">
        <p className="muted">
          {rows[i]?.name || rows[i]?.node}:{" "}
          {query.isError
            ? "The latest check failed. Check this machine’s connection and try again."
            : query.data?.[service]?.reason ||
              (query.isPending ? "Checking this machine…" : "No additional service status reported.")}
        </p>
        {query.dataUpdatedAt > 0 && (
          <small className="muted">
            {query.isError ? "Last successful check: " : "Last checked: "}
            <time dateTime={new Date(query.dataUpdatedAt).toISOString()}>
              {new Date(query.dataUpdatedAt).toLocaleString()}
            </time>
          </small>
        )}
      </div>
    ));
  }
  const checking = machines.isFetching || connections.some((query) => query.isFetching);
  const chatGptStatus = status("chatgpt");
  const githubStatus = status("github");
  const t3Status = status("t3");

  return (
    <section aria-labelledby="connections-title" className="connections-overview card">
      <div className="actions justify-between">
        <h2 id="connections-title">Connections overview</h2>
        <Button
          variant="outline"
          disabled={checking}
          onClick={() => {
            void Promise.all([machines.refetch(), ...connections.map((query) => query.refetch())]);
          }}
        >
          {checking ? "Checking connections…" : "Check connections"}
        </Button>
      </div>
      <p>
        See which services are ready on each machine. Vej can flag items for your attention; it cannot approve
        changes. Its current status is not reported here.
      </p>
      <ul className="connections-list">
        <li>
          <div className="connection-info">
            <strong>ChatGPT</strong>
            <span className="state-pill">{chatGptStatus}</span>
            <p className="muted">
              Configured services do not confirm an active subscription. Canopy does not check subscription
              availability.
            </p>
            {details("chatgpt")}
          </div>
          <a href="/#start-work" className="connection-link">
            Manage ChatGPT
          </a>
        </li>
        <li>
          <div className="connection-info">
            <strong>GitHub</strong>
            <span className="state-pill">{githubStatus}</span>
            <p className="muted">Authorize a GitHub App for repositories where agents can propose PRs.</p>
            {details("github")}
          </div>
          <a href="/#start-work" className="connection-link">
            Set up GitHub
          </a>
        </li>
        <li>
          <div className="connection-info">
            <strong>T3 Code &amp; T3 Connect</strong>
            <span className="state-pill">{t3Status}</span>
            <p className="muted">
              Desktop connection is not tested by Canopy. Open workspaces in T3 Code via SSH or optional T3
              Connect tunnel.
            </p>
            {details("t3")}
            <div className="t3-client-checklist mt-2 text-xs text-muted-foreground">
              <p className="font-semibold text-foreground">Desktop connection checklist:</p>
              <ul className="list-disc pl-4 space-y-1 mt-1">
                <li>
                  Run <code>veg workspace ssh-config &lt;workspace&gt; --install</code> on your computer to
                  safely install the workspace in <code>~/.ssh/config</code>.
                </li>
                <li>
                  On that computer, open T3 Code and connect via SSH to{" "}
                  <code>veg-workspace-&lt;workspace&gt;</code>.
                </li>
              </ul>
            </div>
          </div>
          <a href="/workspaces" className="connection-link">
            View in Workspaces
          </a>
        </li>
      </ul>
    </section>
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
  onDelivered: (message: string, diagnostics?: string, link?: { href: string; label: string }) => void;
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
  const advisory = getUnknownOutcomeAdvisory(
    op.id.map((byte) => byte.toString(16).padStart(2, "0")).join(""),
    row.canonical.digest,
    op.node,
  );
  if (expired && !signing && !done && !advisory.advisory && !advisory.corrupt)
    return (
      <section aria-label="Expired approval">
        <h2>Expired</h2>
        <ApprovalScreen
          pending={row.canonical}
          credentialId={credentialId}
          machineDisplayName={machineDisplayName}
          machineNames={machineNames}
          readOnly
          submit={async () => {
            throw new Error("Expired request cannot be submitted");
          }}
        />
        {op.kind === "workspace-delete" ? (
          <p>
            This deletion request expired. For safety, deletions cannot be automatically recreated. Return to
            Workspaces, re-confirm the exact workspace name, and approve with your passkey.
          </p>
        ) : (
          <p>This request can no longer be approved.</p>
        )}
        {op.kind === "workspace-delete" && <a href="/workspaces">Go to Workspaces</a>}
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
          const link = row?.canonical?.operation ? affectedResourceLink(row.canonical.operation) : undefined;
          onDelivered(
            "Approval delivered. Check the affected workspace or machine to verify its state.",
            result ? JSON.stringify(result) : undefined,
            link,
          );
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
