import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Component, type ReactNode, useEffect, useRef, useState } from "react";
import { type Assertion, api, type Queue, request } from "@/lib/api";
import { hex } from "@/lib/approval";
import { adoptionQuery, useMachines } from "@/lib/machines";
import { storedCredentialId } from "@/lib/passkey";
import { scrollToHashOnce } from "@/lib/scroll-once";
import { getUnknownOutcomeAdvisory } from "@/lib/unknown-advisory";
import { Adoption, joinLink } from "@/routes/adopt/-adopt";
import { ApprovalScreen, affectedResourceLink } from "./approval";
import { Instructions } from "./instructions";
import { Nodes } from "./nodes";
import { Notifications } from "./notifications";
import { FrostEverything } from "./panic";
import { RecoveryCopy } from "./recovery-copy";
import { ReplacePasskey } from "./replace-passkey";
import { SettingsNavigation } from "./settings-navigation";
import { Icon } from "./shell";
import { Button } from "./ui/button";
import { Updates } from "./updates";
import { approvalTitle, useMachineNames } from "./vegetables";
import { WorkspaceSSHKey } from "./workspace-ssh-key";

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
const operationId = (row: Queue[number]) => {
  const id = row?.canonical?.operation?.id;
  return Array.isArray(id) ? hex(Uint8Array.from(id)) : undefined;
};
// Malformed rows have no operation id; they still open so the owner sees why signing is refused.
const rowKey = (row: Queue[number]) => operationId(row) ?? `malformed:${JSON.stringify(row)}`;
export function approvalQueueStatus(row: Queue[number], now: number): string {
  const op = row?.canonical?.operation;
  if (op) {
    const advisory = getUnknownOutcomeAdvisory(operationId(row) ?? "", row.canonical.digest, op.node);
    if (advisory.advisory || advisory.corrupt) return "Result unconfirmed";
  }
  if (row?.expired || (op?.expires ?? Infinity) * 1000 <= now) return "Expired";
  return op?.expires ? `Pending · ${approvalTimeLeft(op.expires, now)}` : "Pending";
}
// Pill tone follows the state language from the Machines page: amber while a decision is open, grey when gone.
export function approvalQueueStatusTone(row: Queue[number], now: number): string {
  const status = approvalQueueStatus(row, now);
  if (status === "Expired") return "state-offline";
  return "state-awaiting";
}
export function Home({ area = "approvals" }: { area?: "approvals" | "machines" | "agents" | "safety" }) {
  const client = useQueryClient();
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (area !== "approvals") return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [area]);
  const machineName = useMachineNames();
  const credentialId = storedCredentialId();
  const machines = useMachines();
  const adoption = useQuery({ ...adoptionQuery, enabled: area === "machines", refetchInterval: 15000 });
  // The link that `veg machine add` prints lands here, on the one approval.
  // It comes first on the page then: the owner came for it, often on a phone.
  const [byLink, setByLink] = useState(() => area === "machines" && !!joinLink(location.hash));
  const [welcomeOpen, setWelcomeOpen] = useState(byLink);
  // The same link pasted into a tab that already shows Machines.
  useEffect(() => {
    if (area !== "machines") return;
    const arrived = () => {
      if (!joinLink(location.hash)) return;
      setByLink(true);
      setWelcomeOpen(true);
    };
    window.addEventListener("hashchange", arrived);
    return () => window.removeEventListener("hashchange", arrived);
  }, [area]);
  const welcomeRef = useRef<HTMLElement>(null);
  const showWelcome =
    welcomeOpen ||
    machines.data?.length === 0 ||
    (Array.isArray(adoption.data) &&
      adoption.data.some((machine) =>
        ["Discovered", "Awaiting approval", "Delivering", "Delivered"].includes(machine.state),
      ));
  useEffect(() => {
    if (welcomeOpen) {
      if (!byLink) welcomeRef.current?.scrollIntoView({ behavior: "smooth" });
      welcomeRef.current?.focus({ preventScroll: byLink });
    }
  }, [welcomeOpen, byLink]);
  const addMachine = showWelcome && (
    <section id="add-machine" className="card welcome-machine" ref={welcomeRef} tabIndex={-1}>
      <Adoption credentialId={credentialId} />
    </section>
  );
  const [approvalStatus, setApprovalStatus] = useState("");
  const [approvalDiagnostics, setApprovalDiagnostics] = useState<string | null>(null);
  const [approvalLink, setApprovalLink] = useState<{ href: string; label: string } | null>(null);
  const [selectedApproval, setSelectedApproval] = useState<string | null>(null);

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
  const rows = Array.isArray(queue.data) ? queue.data : [];
  const detailBackRef = useRef<HTMLButtonElement>(null);
  const detailRef = useRef<HTMLElement>(null);
  const lastSelectedTriggerRef = useRef<HTMLButtonElement | null>(null);
  const previousSelection = useRef<string | null>(null);
  const triggerRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const lastSelectedIndexRef = useRef<number>(-1);
  // On wide screens the detail pane is always visible, so open the first request once instead of an empty
  // pane. Focus stays where it is: the selection is marked as already handled for the focus effect below.
  const autoSelected = useRef(false);
  const firstRow = rows[0];
  useEffect(() => {
    if (area !== "approvals" || autoSelected.current || selectedApproval !== null || !firstRow) return;
    if (navigatedHash.current) return;
    if (typeof window.matchMedia !== "function" || !window.matchMedia("(min-width: 801px)").matches) return;
    autoSelected.current = true;
    const key = rowKey(firstRow);
    previousSelection.current = key;
    setSelectedApproval(key);
  }, [area, firstRow, selectedApproval]);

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

  return (
    <main className="settings-page">
      <header className="page-head">
        <div>
          <h1
            id={area === "approvals" ? "approvals-title" : undefined}
            tabIndex={area === "approvals" ? -1 : undefined}
          >
            {area === "approvals"
              ? "Approvals"
              : area === "machines"
                ? "Machines"
                : area === "agents"
                  ? "Global instructions"
                  : "Safety & account"}
          </h1>
          <p className="subtitle">
            {area === "approvals"
              ? "Changes that need your passkey."
              : area === "machines"
                ? "The computers in your garden, and their updates."
                : area === "agents"
                  ? "What every agent in every workspace is told."
                  : "Notifications, your passkey, and the stop for everything."}
          </p>
        </div>
        {area === "machines" && (
          <Button
            variant="outline"
            aria-expanded={showWelcome}
            aria-controls="add-machine"
            onClick={() => {
              if (welcomeOpen) {
                welcomeRef.current?.scrollIntoView({ behavior: "smooth" });
                welcomeRef.current?.focus();
              } else setWelcomeOpen(true);
            }}
          >
            <Icon name="plus" />
            Add a machine
          </Button>
        )}
      </header>
      {area !== "machines" && <SettingsNavigation area={area} />}
      {area === "machines" && (
        <>
          {byLink && addMachine}
          <Nodes welcome={!byLink && addMachine} />
          <Updates />
        </>
      )}
      {area === "approvals" && (
        <section id="approvals" aria-labelledby="approvals-title">
          {queue.isPending && <p role="status">Loading approvals…</p>}
          {queue.error && (
            <p role="alert">
              Queue unavailable: {String(queue.error)}. Pending actions remain blocked. Sign in again or
              reconnect to the hub.
            </p>
          )}
          {queue.isSuccess && !rows.length && (
            <div className="approvals-empty">
              <Icon name="check" />
              <p id="approvals-empty-status" tabIndex={-1}>
                No pending changes
              </p>
            </div>
          )}
          {/* Always here, so what an approval did is announced when it arrives. */}
          <div role="status" className="delivery-status">
            {approvalStatus && (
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
            )}
            {approvalStatus && approvalDiagnostics && (
              <details className="delivery-diagnostics">
                <summary>Delivery diagnostics</summary>
                <pre>{approvalDiagnostics}</pre>
              </details>
            )}
          </div>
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
                <p className="approval-list-label">
                  {rows.length} {rows.length === 1 ? "request" : "requests"}
                </p>
                {rows.map((row) => (
                  <Button
                    key={rowKey(row)}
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
                    <strong>
                      {row?.canonical?.operation
                        ? approvalTitle(row.canonical.operation, machineName(row.canonical.operation.node))
                        : "Change from hub"}
                    </strong>
                    <small>
                      {row?.canonical?.operation?.node === "batch"
                        ? "Selected machines"
                        : machineName(row?.canonical?.operation?.node ?? "")}
                    </small>
                    <span className={`state-pill ${approvalQueueStatusTone(row, now)}`}>
                      {approvalQueueStatus(row, now)}
                    </span>
                  </Button>
                ))}
              </nav>
            )}
            {rows.length > 0 && selectedApproval === null && (
              <div className="approval-placeholder" aria-hidden="true">
                <Icon name="shield" />
                <p>
                  <strong>Select a request to review it.</strong>
                  You will see exactly what changes before your passkey approves it.
                </p>
              </div>
            )}
            {rows
              .filter((row) => selectedApproval !== null && rowKey(row) === selectedApproval)
              .map((row) => (
                <section key={rowKey(row)} ref={detailRef} tabIndex={-1} aria-label="Selected approval">
                  <QueueCardBoundary>
                    <QueueCard
                      row={row}
                      expired={row?.expired || (row?.canonical?.operation?.expires ?? Infinity) * 1000 <= now}
                      dismiss={async () => {
                        await api.dismissApproval(rowKey(row));
                        await client.cancelQueries({ queryKey: ["approvals"] });
                        client.setQueryData<Queue>(["approvals"], (old) =>
                          old?.filter((entry) => rowKey(entry) !== rowKey(row)),
                        );
                        setSelectedApproval((current) => (current === rowKey(row) ? null : current));
                        setApprovalStatus("Request dismissed from Approvals.");
                        setApprovalDiagnostics(null);
                        setApprovalLink(null);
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
      {area === "agents" && (
        <>
          <Instructions />
          <WorkspaceSSHKey />
        </>
      )}
      {area === "safety" && (
        <>
          <Notifications />
          <ReplacePasskey />
          <RecoveryCopy />
          <section>
            <h2>Stop all work</h2>
            <p>Frost stops every agent on every machine at once. Thawing needs your passkey.</p>
            <FrostEverything />
          </section>
        </>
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
  dismiss: () => Promise<void>;
  machineDisplayName: string;
  machineNames: (node: string) => string;
  credentialId: string;
  onDelivered: (message: string, diagnostics?: string, link?: { href: string; label: string }) => void;
  refresh: () => Promise<void>;
}) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const op = row.canonical.operation;
  const canRecreate = ["workspace-create", "model-route"].includes(op.kind);
  async function recreate() {
    setBusy(true);
    setError("");
    try {
      const base = `/owner/nodes/${encodeURIComponent(op.node)}`;
      if (op.kind === "workspace-create")
        await request("POST", `${base}/workspaces`, JSON.parse(op.parameters.workspace ?? "null"));
      else if (op.kind === "model-route") await request("POST", `${base}/model-route`);
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div id={`approvals-${operationId(row)}`}>
      <ApprovalScreen
        readOnly={expired}
        onDismiss={dismiss}
        expiredActions={
          canRecreate && (
            <Button disabled={busy} onClick={recreate}>
              {busy ? "Preparing…" : "Create again"}
            </Button>
          )
        }
        pending={row.canonical}
        machineDisplayName={machineDisplayName}
        machineNames={machineNames}
        credentialId={credentialId}
        submit={async (assertion) => {
          const result = await api.approve({
            operation: row.canonical.operation,
            assertion: assertion as Assertion,
          });
          const link = row?.canonical?.operation
            ? affectedResourceLink(row.canonical.operation, machineNames)
            : undefined;
          onDelivered(
            // The last step of a thaw is the owner's, and the request that said so has just closed.
            op.kind === "thaw"
              ? `${machineDisplayName} is thawing. Stop and start each workspace on it so its agents can use your models again.`
              : "Approval delivered. Check the affected workspace or machine to verify its state.",
            result ? JSON.stringify(result) : undefined,
            link,
          );
          await refresh();
          return result;
        }}
      />
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

export function approvalTimeLeft(expires: number, now: number): string {
  const seconds = Math.max(0, Math.ceil(expires - now / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} left`;
}
