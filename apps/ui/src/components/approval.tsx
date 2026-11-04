import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader } from "@/components/ui/card";
import type { Operation, Pending } from "@/lib/api";
import {
  hex,
  operationDigest,
  sortedParameters,
  validateOperation,
  verifiedChallenge,
  visibleText,
} from "@/lib/approval";
import { saveCredentialId, signOperation } from "@/lib/passkey";
import {
  clearUnknownOutcomeAdvisory,
  getUnknownOutcomeAdvisory,
  recordUnknownOutcomeAdvisory,
} from "@/lib/unknown-advisory";
import { Icon } from "./shell";
import { approvalTitle, VegIcon } from "./vegetables";
import { type AccessPair, accessWarning, workspaceReach } from "./workspace-access";

export function affectedResourceLink(op: Operation): { href: string; label: string } {
  if (
    op.kind === "workspace-delete" ||
    op.kind === "workspace-create" ||
    op.kind === "workspace-access" ||
    op.kind === "restore" ||
    op.kind === "snapshot" ||
    op.kind === "checkpoint" ||
    op.kind === "clear-pause" ||
    op.kind === "egress" ||
    op.kind === "publish"
  ) {
    const ws = op.parameters?.workspace || op.target;
    return { href: "/workspaces", label: ws ? `Verify workspace ${ws}` : "Verify workspace" };
  }
  if (op.kind === "template-edit") {
    return { href: "/settings#templates", label: "Verify templates in Settings" };
  }
  return { href: "/machines", label: `Verify machine ${op.node || "state"}` };
}
export function ApprovalScreen({
  pending,
  credentialId,
  submit,
  machineDisplayName = "This machine",
  machineNames,
  onBusyChange,
  onDismiss,
  readOnly = false,
}: {
  readOnly?: boolean;
  onBusyChange?: (busy: boolean) => void;
  onDismiss?: () => void;
  machineDisplayName?: string;
  machineNames?: (node: string) => string;
  pending: Pending;
  credentialId: string;
  submit: (assertion: unknown) => Promise<unknown>;
}) {
  const machineName = (node: string) =>
    node === "batch"
      ? "Selected machines"
      : node === pending.operation.node
        ? machineDisplayName
        : (machineNames?.(node) ?? node);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const [computed, setComputed] = useState("");
  useEffect(() => {
    let active = true;
    setComputed("");
    operationDigest(pending.operation)
      .then((digest) => {
        if (active) setComputed(hex(digest));
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [pending.operation]);
  const opIdHex = Array.isArray(pending.operation?.id)
    ? pending.operation.id.map((b) => b.toString(16).padStart(2, "0")).join("")
    : "";
  const [initialAdvisory] = useState(() =>
    getUnknownOutcomeAdvisory(opIdHex, pending.digest, pending.operation?.node ?? ""),
  );
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [outcomeUnknown, setOutcomeUnknown] = useState(
    Boolean(initialAdvisory.advisory) || initialAdvisory.corrupt,
  );
  const [acknowledged, setAcknowledged] = useState(Boolean(initialAdvisory.advisory?.acknowledgedAt));
  const [storageCorrupt, setStorageCorrupt] = useState(initialAdvisory.corrupt);
  const [submitError, setSubmitError] = useState(
    initialAdvisory.corrupt
      ? "Browser advisory storage is corrupt for this operation. Signing is suppressed for safety until verified on the machine."
      : "",
  );
  const [storageUnavailableWarning, setStorageUnavailableWarning] = useState(
    !initialAdvisory.storageAvailable,
  );
  useEffect(() => {
    const adv = getUnknownOutcomeAdvisory(opIdHex, pending.digest, pending.operation?.node ?? "");
    if (adv.advisory || adv.corrupt) {
      setOutcomeUnknown(true);
      setAcknowledged(Boolean(adv.advisory?.acknowledgedAt));
      setStorageCorrupt(adv.corrupt);
      setSubmitError(
        adv.corrupt
          ? "Browser advisory storage is corrupt for this operation. Signing is suppressed for safety until verified on the machine."
          : "",
      );
    }
  }, [opIdHex, pending.digest, pending.operation?.node]);
  useEffect(() => {
    onBusyChange?.(busy || Boolean(error) || outcomeUnknown);
  }, [busy, error, outcomeUnknown, onBusyChange]);
  try {
    validateOperation(pending.operation);
  } catch {
    return <p role="alert">Invalid operation. Refusing to sign.</p>;
  }
  const op = pending.operation;
  const expired = readOnly || op.expires * 1000 <= now;
  let accessPairs: AccessPair[] | undefined;
  if (op.kind === "workspace-access") {
    try {
      accessPairs = JSON.parse(op.parameters.policy ?? "null").policy.pairs;
      if (
        !Array.isArray(accessPairs) ||
        accessPairs.length > 64 ||
        !accessPairs.every(
          (p) =>
            p &&
            typeof p.source === "string" &&
            typeof p.target === "string" &&
            /^ws-[a-z][a-z0-9-]*$/.test(p.source) &&
            /^ws-[a-z][a-z0-9-]*$/.test(p.target) &&
            p.source !== p.target &&
            Number.isInteger(p.timeout_seconds) &&
            p.timeout_seconds >= 1 &&
            p.timeout_seconds <= 900 &&
            Number.isInteger(p.output_bytes) &&
            p.output_bytes >= 1 &&
            p.output_bytes <= 8192 &&
            Number.isInteger(p.calls_per_minute) &&
            p.calls_per_minute >= 1 &&
            p.calls_per_minute <= 30 &&
            p.concurrency === 1,
        )
      )
        throw new Error();
    } catch {
      return <p role="alert">Invalid workspace access policy. Refusing to sign.</p>;
    }
  }
  let updateNodes: string[] = [];
  if (op.kind === "os-update") {
    try {
      const nodes: unknown = JSON.parse(op.parameters.nodes ?? "null");
      if (!Array.isArray(nodes) || !nodes.length || !nodes.every((n) => typeof n === "string"))
        throw new Error("Invalid update selection");
      updateNodes = nodes;
    } catch {
      return <p role="alert">Invalid update selection. Refusing to sign.</p>;
    }
  }
  let diff: Record<string, unknown> = {};
  try {
    diff = JSON.parse(op.parameters.canonical_diff ?? "{}");
  } catch {
    /* Raw value stays visible. */
  }
  let create:
    | { name: string; size_gib: number; vcpu: number; memory_gib: number; template: string }
    | undefined;
  if (op.kind === "workspace-create") {
    try {
      create = JSON.parse(op.parameters.workspace ?? "null");
    } catch {
      return <p role="alert">Invalid workspace request. Refusing to sign.</p>;
    }
    if (
      !create ||
      create.name !== op.target ||
      ![create.size_gib, create.vcpu, create.memory_gib].every(Number.isInteger) ||
      typeof create.template !== "string"
    )
      return <p role="alert">Invalid workspace request. Refusing to sign.</p>;
  }
  let modelLimits:
    | {
        task_limit: { tokens: bigint; requests: bigint };
        day_limit: { tokens: bigint; requests: bigint };
        max_input_tokens: bigint;
        max_output_tokens: bigint;
      }
    | undefined;
  if (op.kind === "model-route") {
    try {
      // Reviver source preserves the canonical u64 digits before JS rounds them.
      // Older engines can still display safe integers; unsafe ones fail closed.
      modelLimits = JSON.parse(
        op.parameters.broker_config ?? "null",
        (_key, value, context?: { source?: string }) => {
          if (typeof value !== "number") return value;
          const raw = context?.source ?? (Number.isSafeInteger(value) ? String(value) : "");
          return /^\d+$/.test(raw) ? BigInt(raw) : null;
        },
      );
    } catch {
      return <p role="alert">Invalid broker configuration. Refusing to sign.</p>;
    }
    if (
      !modelLimits ||
      ![
        modelLimits.task_limit?.tokens,
        modelLimits.task_limit?.requests,
        modelLimits.day_limit?.tokens,
        modelLimits.day_limit?.requests,
        modelLimits.max_input_tokens,
        modelLimits.max_output_tokens,
      ].every((n) => typeof n === "bigint" && n >= 0n && n <= 18446744073709551615n)
    )
      return <p role="alert">Invalid broker limits. Refusing to sign.</p>;
  }
  const workspace =
    create?.name ||
    (op.kind !== "workspace-create" ? op.parameters.workspace : "") ||
    (typeof diff?.workspace === "string" ? diff.workspace : "");
  const task = op.parameters.task || (typeof diff?.task === "string" ? diff.task : "");
  const hidden =
    [op.kind, op.node, op.target, ...Object.keys(op.parameters)].some((v) => visibleText(v, true) !== v) ||
    Object.values(op.parameters).some((v) => visibleText(v) !== v);
  const affected = affectedResourceLink(op);
  async function approve() {
    if (expired) return;
    setBusy(true);
    setError("");
    setOutcomeUnknown(false);
    setSubmitError("");
    let assertion: Awaited<ReturnType<typeof signOperation>>;
    try {
      if (op.kind === "rotate-owner" && (!op.parameters.rp_id || !op.parameters.origin))
        throw new Error("New owner RP ID and origin are required");
      await verifiedChallenge(pending);
      assertion = await signOperation(pending, credentialId);
    } catch (e) {
      setError(String(e));
      setBusy(false);
      return;
    }
    // Persist before dispatch: a reload while the request is in flight is also uncertain.
    const saved = recordUnknownOutcomeAdvisory({
      opId: opIdHex,
      digest: pending.digest,
      destination: op.node,
      recordedAt: Date.now(),
    });
    if (!saved.persisted) setStorageUnavailableWarning(true);
    try {
      await submit(assertion);
      // The node verified this exact passkey; remember it for later approvals.
      saveCredentialId(assertion.id);
      clearUnknownOutcomeAdvisory(opIdHex, pending.digest, op.node);
      setDone(true);
    } catch (e) {
      const errStr = String(e);
      setOutcomeUnknown(true);
      setSubmitError(errStr);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Card>
      <CardHeader>
        <span className="state-pill">
          {outcomeUnknown
            ? "Result unconfirmed"
            : done
              ? "Approval delivered"
              : expired
                ? "Expired"
                : "Needs your passkey"}
        </span>
        {!outcomeUnknown && !done && !expired && (
          <p className="muted">Expires in {Math.max(0, Math.ceil((op.expires - now / 1000) / 60))} min</p>
        )}
        <h2>{approvalTitle(op, machineName(op.node))}</h2>
      </CardHeader>
      <CardContent>
        {hidden && (
          <p role="note" className="unicode-warning">
            Warning: non-ASCII identifiers or invisible/control characters shown as Unicode escapes.
          </p>
        )}
        <section className="change-summary">
          <h3>What will change</h3>
          {op.kind === "os-update" && (
            <section className="update-selection" aria-label="OS update selection">
              <p>
                Update these machines to VegetableOS {visibleText(op.parameters.version ?? "", true)}. Running
                tasks stop before each machine restarts. The hub updates last.
              </p>
              <p>Machines:</p>
              <ul>
                {updateNodes.map((id) => (
                  <li key={id}>
                    <VegIcon name={machineNames?.(id) ?? id} />
                    <span>
                      {visibleText(machineNames?.(id) ?? id, true)}
                      <small>
                        <code>{visibleText(id, true)}</code>
                      </small>
                    </span>
                  </li>
                ))}
              </ul>

              <p>Full image digest:</p>
              <code className="update-digest">{visibleText(op.parameters.image_digest ?? "", true)}</code>
              <p>Manifest digest:</p>
              <code className="update-digest">{visibleText(op.parameters.manifest_digest ?? "", true)}</code>
              <p>Every selected machine verifies this approval and the signed release before staging.</p>
            </section>
          )}

          {op.kind === "os-update" && (op.node !== "batch" || op.target !== "fleet") && (
            <p className="deletion-warning">
              Unusual OS update node or target: {visibleText(op.node, true)} / {visibleText(op.target, true)}
            </p>
          )}
          {/* The node always signs thaw/node and rotate-owner/owner; anything else is unusual and shown. */}
          {((op.kind === "thaw" && op.target !== "node") ||
            (op.kind === "rotate-owner" && op.target !== "owner")) && (
            <p className="deletion-warning">Unusual target: {visibleText(op.target, true)}</p>
          )}
          {!["change-set", "os-update", "workspace-delete", "t3-connect"].includes(op.kind) && (
            <p>
              {create
                ? `Create workspace ${visibleText(create.name, true)}: ${create.size_gib} GiB disk, ${create.vcpu} CPU cores, ${create.memory_gib} GiB memory, template ${visibleText(create.template, true)}`
                : op.kind === "repository-bind"
                  ? `Bind workspace ${visibleText(op.target, true)} to ${visibleText(op.parameters.repository ?? "", true)} (repository ID ${visibleText(op.parameters.repository_id ?? "", true)}, installation ${visibleText(op.parameters.installation_id ?? "", true)}, default branch ${visibleText(op.parameters.default_branch ?? "", true)}). Enables host staging after quota and configuration validation. The App key stays on the hub. Guarded publication is separate; this does not approve every push.`
                  : op.kind === "repository-unbind"
                    ? `Unbind ${visibleText(op.parameters.repository ?? "", true)} from workspace ${visibleText(op.target, true)}. Disables host staging and preserves repositories and ledgers. It cannot undo GitHub pushes.`
                    : op.kind === "github-connect"
                      ? `Install GitHub App ${visibleText(op.parameters.slug ?? "", true)} (ID ${visibleText(op.parameters.app_id ?? "", true)}) on this hub. Its private key stays on the host. This does not bind a repository.`
                      : op.kind === "model-route"
                        ? op.parameters.previous_state === "absent"
                          ? "Turn on ChatGPT for agents: creates the model broker with these limits"
                          : "Turn on ChatGPT for agents. Existing quotas stay in place. Sign-in alone does not turn this on."
                        : op.kind === "thaw"
                          ? `Lets agents on ${machineName(op.node)} run again. Tokens stay revoked until reissued.`
                          : op.kind === "clear-pause"
                            ? `Clears the pause for ${visibleText(op.target, true)}. Existing quotas still apply.`
                            : op.kind === "restore"
                              ? `Restores workspace ${visibleText(op.target, true)}’s local disk. It cannot undo pushes, messages or spend.`
                              : op.kind === "rotate-owner"
                                ? "Replaces the pinned owner passkey. Review the new key below."
                                : op.kind === "egress"
                                  ? `Allows outgoing traffic to ${visibleText(op.parameters.host ?? "")}:${visibleText(op.parameters.port ?? "")} until ${new Date(Number(op.parameters.expiry) * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })}.`
                                  : op.kind === "publish"
                                    ? `${/^0+$/.test(op.parameters.new_head ?? "") ? "Deletes" : /^0+$/.test(op.parameters.expected_head ?? "") ? `Creates ${visibleText(op.parameters.branch ?? "")} at ${visibleText(op.parameters.new_head ?? "")} on ${visibleText(op.parameters.repo ?? "")}, only if it does not exist yet` : `Pushes ${visibleText(op.parameters.new_head ?? "")} to`}${/^0+$/.test(op.parameters.expected_head ?? "") && !/^0+$/.test(op.parameters.new_head ?? "") ? "" : ` ${visibleText(op.parameters.branch ?? "")} on ${visibleText(op.parameters.repo ?? "")}`}`
                                    : op.kind === "template-edit"
                                      ? `Updates template ${visibleText(op.target, true)}`
                                      : `${visibleText(op.kind, true)}: ${visibleText(op.target, true)}`}
            </p>
          )}
          {op.kind === "workspace-delete" && (
            <div>
              <p className="deletion-warning">
                Permanently deletes workspace {visibleText(op.target, true)} on {machineName(op.node)}: its
                VM, its /workspace disk and all its snapshots. This cannot be undone; snapshots and restore
                cannot bring it back. Pushed code, sent messages and spend are not affected.
              </p>
              <p>
                Size: {visibleText(op.parameters.size ?? "Unavailable", true)} · Created:{" "}
                {op.parameters.created_at
                  ? Number.isFinite(Date.parse(op.parameters.created_at))
                    ? new Date(op.parameters.created_at).toLocaleString()
                    : visibleText(op.parameters.created_at, true)
                  : "Unavailable"}
              </p>
            </div>
          )}
          {op.kind === "t3-connect" && (
            <div>
              <p>
                {op.parameters.enabled === "true" ? "Enable" : "Disable"} T3 Connect for{" "}
                {visibleText(op.target, true)}. Approval stops the workspace; start it again to continue.
              </p>
              {op.parameters.enabled === "true" ? (
                <>
                  <p>
                    Opens clerk.t3.codes and relay.t3.codes on HTTPS 443; for one hour opens github.com,
                    release-assets.githubusercontent.com, objects.githubusercontent.com, api.github.com,
                    registry.npmjs.org and t3.codes. Opens TCP 7844 to 198.41.192.0/24 and 198.41.200.0/24,
                    plus restricted argotunnel discovery DNS at 10.231.0.1:5354.
                  </p>
                  <p>
                    Any process in this workspace can run cloudflared with an attacker tunnel token over TCP
                    7844, opening a bidirectional internet channel and effectively ending egress-allowlist
                    protection for this workspace.
                  </p>
                </>
              ) : (
                <p>This removes the T3 Connect network exceptions. Revoke the T3 login separately.</p>
              )}
            </div>
          )}
          {accessPairs && (
            <div>
              <h3>Workspace access</h3>
              <p>These pairs replace all standing workspace command permissions on this machine.</p>
              <p>{accessWarning}</p>
              {[...new Set(accessPairs.map((p) => p.source))].sort().map((source) => (
                <p key={`reach:${source}`}>
                  {visibleText(source, true)} can reach (directly or through other workspaces):{" "}
                  {workspaceReach(accessPairs, source)
                    .map((t) => visibleText(t, true))
                    .join(", ")}
                  .
                </p>
              ))}
              {accessPairs.length ? (
                accessPairs.map((p) => (
                  <p key={`${p.source}:${p.target}`}>
                    Agents in {visibleText(p.source, true)} can run any command as ubuntu in{" "}
                    {visibleText(p.target, true)}. Up to {p.timeout_seconds} seconds, {p.output_bytes} output
                    bytes and {p.calls_per_minute} calls per minute. No per-call grants.
                  </p>
                ))
              ) : (
                <p>Remove all workspace command permissions.</p>
              )}
              <p>
                Same machine only. No network access or SSH keys between workspaces. Every command is audited.
              </p>
            </div>
          )}
          {modelLimits && (
            <p>
              Per task: {modelLimits.task_limit.tokens.toLocaleString("en-US")} tokens,{" "}
              {modelLimits.task_limit.requests.toLocaleString("en-US")} requests. Per UTC day (all tasks):{" "}
              {modelLimits.day_limit.tokens.toLocaleString("en-US")} tokens,{" "}
              {modelLimits.day_limit.requests.toLocaleString("en-US")} requests. Per request: up to{" "}
              {modelLimits.max_input_tokens.toLocaleString("en-US")} input tokens and{" "}
              {modelLimits.max_output_tokens.toLocaleString("en-US")} output tokens. The exact configuration
              is under Technical details.
            </p>
          )}
          {op.kind === "publish" && (
            <p className={/^0+$/.test(op.parameters.new_head ?? "") ? "deletion-warning" : undefined}>
              {/^0+$/.test(op.parameters.new_head ?? "") &&
                "Warning: this deletes the remote branch or tag. "}
              {!/^0+$/.test(op.parameters.expected_head ?? "") &&
                `Only if the branch is still at ${visibleText(op.parameters.expected_head ?? "")}. `}
              Restore cannot undo this push.
            </p>
          )}
          {!["os-update", "workspace-create", "model-route"].includes(op.kind) && (
            <ChangeParameters kind={op.kind} parameters={op.parameters} now={now} />
          )}
        </section>
        <dl className="approval-facts">
          <div>
            <dt>{op.kind === "os-update" ? "Machines" : "Machine"}</dt>
            <dd>
              {op.kind === "os-update" ? (
                <>{updateNodes.length} selected</>
              ) : (
                <>
                  <VegIcon name={machineName(op.node)} /> {machineName(op.node)}
                  <small>
                    <code>{visibleText(op.node, true)}</code>
                  </small>
                </>
              )}
            </dd>
          </div>
          {workspace && (
            <div>
              <dt>Workspace</dt>
              <dd>{visibleText(workspace, true)}</dd>
            </div>
          )}
          {task && (
            <div>
              <dt>Task</dt>
              <dd>{visibleText(task, true)}</dd>
            </div>
          )}
        </dl>
        <details open={op.kind === "os-update"}>
          <summary>Technical details</summary>
          <section aria-label="Signed operation">
            <dl className="operation">
              <dt>Action</dt>
              <dd>
                <CopyRow value={visibleText(op.kind, true)} label="Copy action" />
              </dd>
              <dt>Machine</dt>
              <dd>
                <CopyRow value={visibleText(op.node, true)} label="Copy machine" />
              </dd>
              <dt>Target</dt>
              <dd>
                <CopyRow value={visibleText(op.target, true)} label="Copy target" />
              </dd>
              {[
                ...sortedParameters(op),
                ...(create
                  ? Object.entries(create).map(([k, v]) => [`workspace.${k}`, String(v)] as const)
                  : []),
              ].map(([k, v]) => (
                <div key={k}>
                  <dt>Parameter: {visibleText(k, true)}</dt>
                  <dd>
                    <CopyRow value={visibleText(v)} label={`Copy parameter ${visibleText(k, true)}`} />
                  </dd>
                </div>
              ))}
            </dl>

            <dl>
              <dt>Single-use ID</dt>
              <dd>
                <CopyRow value={op.id.map((x) => x.toString(16).padStart(2, "0")).join("")} label="Copy ID" />
              </dd>
              <dt>Expires (Unix seconds)</dt>
              <dd>
                {op.expires} · {new Date(op.expires * 1000).toLocaleString()} (local time) ·{" "}
                {Math.max(0, (op.expires - now / 1000) / 60).toFixed(1)} minutes remaining
                <CopyRow value={String(op.expires)} label="Copy expiry" showValue={false} />
              </dd>
              <dt>
                {computed ? "Browser-computed digest (SHA-256)" : "Digest claimed by hub (not yet verified)"}
              </dt>
              <dd>
                <CopyRow value={computed || pending.digest} />
              </dd>
            </dl>
          </section>
          <CopyRow
            value={JSON.stringify({ operation: op, digest: computed || pending.digest }, null, 2)}
            label="Copy canonical JSON"
            pretty
          />
        </details>
        {computed && computed !== pending.digest && <p role="alert">Digest mismatch. Refusing to sign.</p>}
        {op.kind === "rotate-owner" && (
          <section aria-label="New owner key">
            <h4>New owner key</h4>
            <dl>
              <dt>RP ID</dt>
              <dd>{op.parameters.rp_id || "Missing — refuse rotation"}</dd>
              <dt>Origin</dt>
              <dd>{op.parameters.origin || "Missing — refuse rotation"}</dd>
            </dl>
          </section>
        )}
        {outcomeUnknown && (
          <div
            role="alert"
            className="outcome-unknown-banner mt-3 p-3 rounded-lg border border-amber-500/40 bg-amber-500/10"
          >
            <h4 className="font-semibold text-base mb-1">OUTCOME UNKNOWN</h4>
            <p className="text-sm">
              The request was signed with your passkey, but we could not confirm the result. It may have
              reached the machine and already changed its state.
            </p>
            <p className="text-sm my-1">
              Verify the affected workspace or machine state directly before taking further action. Do not
              replay or re-sign this request.
            </p>
            {op.expires * 1000 <= now && (
              <p className="text-xs font-semibold text-amber-700 dark:text-amber-300 my-1">
                Notice: The request signing window has expired. The outcome remains uncertain.
              </p>
            )}
            {storageCorrupt && (
              <p className="text-xs text-amber-700 dark:text-amber-300 font-semibold my-1">
                Advisory storage is corrupt for this operation. Signing is suppressed for safety until
                verified on the machine.
              </p>
            )}
            <p className="text-sm my-1">
              {op.kind === "workspace-delete"
                ? `On ${machineName(op.node)}, check whether ${visibleText(op.target)} is still listed in Workspaces. If it is absent, do not prepare another deletion. If it is still present, refresh its state before deciding whether to prepare a new request.`
                : "Open the affected resource and check whether the requested change took effect on the selected machine. If it did not, prepare a new request there after checking its current state."}
            </p>
            {acknowledged && (
              <p role="status" className="text-sm my-1">
                You marked this as checked. Canopy has not verified the result. This signed request will not
                be offered for approval again.
              </p>
            )}
            <div className="actions flex items-center gap-3 mt-2 flex-wrap">
              <a href={affected.href} className="verify-resource-link text-sm underline font-medium">
                {affected.label} &rarr;
              </a>
              <Button
                variant="outline"
                size="sm"
                disabled={acknowledged}
                onClick={() => {
                  const existing = getUnknownOutcomeAdvisory(opIdHex, pending.digest, op.node).advisory;
                  const result = recordUnknownOutcomeAdvisory({
                    opId: opIdHex,
                    digest: pending.digest,
                    destination: op.node,
                    recordedAt: existing?.recordedAt ?? Date.now(),
                    acknowledgedAt: Date.now(),
                  });
                  setAcknowledged(true);
                  setStorageCorrupt(false);
                  if (!result.persisted) setStorageUnavailableWarning(true);
                }}
              >
                I checked the machine’s state
              </Button>
              {onDismiss && (
                <Button variant="outline" size="sm" onClick={onDismiss}>
                  Dismiss
                </Button>
              )}
            </div>
            {storageUnavailableWarning && (
              <p className="text-xs text-amber-700 dark:text-amber-300 mt-2">
                Storage unavailable: this warning cannot be saved across browser reloads. Verify machine state
                before leaving this page.
              </p>
            )}
            {submitError && (
              <details className="delivery-diagnostics mt-2">
                <summary className="text-xs text-muted-foreground cursor-pointer">
                  Technical diagnostics
                </summary>
                <pre className="text-xs overflow-x-auto p-2 bg-muted/40 rounded mt-1">{submitError}</pre>
              </details>
            )}
          </div>
        )}
        {expired && !outcomeUnknown && (
          <div role="status">
            <p>
              This request expired. Check the current state before preparing a fresh request; this request
              cannot be signed again.
            </p>
            <a href={affected.href}>{affected.label}</a>
          </div>
        )}
        {!outcomeUnknown && !expired && (
          <div className="approval-actions">
            <Button
              variant={op.kind === "workspace-delete" ? "danger" : "default"}
              onClick={approve}
              disabled={busy || done}
            >
              <Icon name="key" />{" "}
              {busy
                ? "Checking and signing…"
                : op.kind === "workspace-delete"
                  ? "Permanently delete with passkey"
                  : "Approve with passkey"}
            </Button>
          </div>
        )}
        <p className="verify-note">
          {op.kind === "os-update"
            ? "Every selected machine checks your passkey itself."
            : `${machineName(op.node)} checks your passkey itself.`}{" "}
          Only you can approve — the assistant cannot.
        </p>
        {op.kind === "restore" && (
          <p>Restoring brings back the local disk only. It cannot undo pushes, messages or spend.</p>
        )}
        {error && (
          <>
            <p role="alert">{error}</p>
            {onDismiss && (
              <Button variant="outline" onClick={onDismiss}>
                Dismiss
              </Button>
            )}
          </>
        )}
        {done && <p role="status">Approval delivered. The machine is the authority.</p>}
      </CardContent>
    </Card>
  );
}

function CopyRow({
  value,
  label = "Copy digest",
  showValue = true,
  pretty = false,
}: {
  value: string;
  label?: string;
  showValue?: boolean;
  pretty?: boolean;
}) {
  const [status, setStatus] = useState("");
  return (
    <div className="copy-row">
      {showValue &&
        (pretty ? (
          <pre>
            {value
              .split("\n")
              .map((line) => visibleText(line))
              .join("\n")}
          </pre>
        ) : (
          <code>{value}</code>
        ))}
      <Button
        variant="ghost"
        className="copy-button"
        aria-label={label}
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(value);
            setStatus("Copied");
          } catch {
            setStatus(`Select the ${label.replace(/^Copy /, "")} to copy it.`);
          }
        }}
      >
        <svg
          width="14"
          height="14"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          aria-hidden="true"
        >
          <rect x="8" y="8" width="12" height="12" rx="2" />
          <path d="M16 8V4H4v12h4" />
        </svg>
      </Button>
      <span className="sr-only" aria-live="polite">
        {status}
      </span>
    </div>
  );
}

function ChangeParameters({
  kind,
  parameters,
  now,
}: {
  kind: string;
  parameters: Record<string, string>;
  now: number;
}) {
  const rows: string[] = [];
  const text = (value: unknown): string =>
    visibleText(typeof value === "string" ? value : JSON.stringify(value));
  const add = (key: string, value: unknown, fields: Record<string, unknown>) => {
    if (
      value == null ||
      value === "" ||
      (Array.isArray(value) && !value.length) ||
      (typeof value === "object" && !Object.keys(value).length)
    )
      return;

    const values = Array.isArray(value) ? value : [value];
    const verbs: Record<string, string> = {
      ports: "Opens port",
      credential_types: "Grants the credential type",
      mcp: "Enables MCP server",
      skills: "Installs skill",
      runtime: "Runs in the runtime",
      recipe: "Installs recipe",
      workspace: "In workspace",
      task: "For task",
    };
    if (key === "runtime" && typeof value === "object" && !Array.isArray(value)) {
      const labels: Record<string, string> = {
        vcpu: "vCPU",
        memory_gib: "Memory (GiB)",
        disk_gib: "Disk (GiB)",
        bridge: "Network bridge",
        ingress_ports: "Ingress ports",
        guest_docker_override: "Guest Docker override",
        reserved_address: "Reserved address",
      };
      for (const [field, item] of Object.entries(value)) {
        const bridge: Record<string, string> = {
          operator: "Operator network",
          bot: "Bot network",
          workspace: "Workspace network",
        };
        rows.push(
          `${labels[field] ?? visibleText(field, true)}: ${field === "bridge" ? (bridge[String(item)] ?? text(item)) : item === null ? "None" : typeof item === "boolean" ? (item ? "Enabled" : "Disabled") : Array.isArray(item) ? item.map(text).join(", ") || "None" : text(item)}`,
        );
      }
    } else if (["bot", "provisioning"].includes(key)) {
      const describe = (v: unknown): string =>
        v && typeof v === "object"
          ? Object.entries(v)
              .map(([k, item]) => `${visibleText(k, true)}: ${describe(item)}`)
              .join(", ")
          : text(v);
      rows.push(`${key === "bot" ? "Configures bot" : "Provisions workspace"} (${describe(value)})`);
    } else if (key === "egress") {
      const expiry = fields.egress_expires_utc;
      const minutes = typeof expiry === "number" ? Math.max(0, Math.ceil((expiry * 1000 - now) / 60000)) : 0;
      const until =
        typeof expiry === "number"
          ? ` until ${new Date(expiry * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })} (in ${minutes >= 60 ? `${Math.ceil(minutes / 60)} hour${minutes > 60 ? "s" : ""}` : `${minutes} minutes`}). Existing shorter grants are kept.`
          : "";
      for (const v of values) rows.push(`Allows outgoing traffic to ${text(v)}${until}`);
    } else if (
      key === "egress_expires_utc" &&
      fields.egress &&
      Array.isArray(fields.egress) &&
      fields.egress.length
    ) {
      return;
    } else if (verbs[key]) {
      for (const v of values) {
        rows.push(
          key === "runtime"
            ? `Runs in the ${text(v)} runtime`
            : key === "credential_types"
              ? `Grants the ${text(v)} credential`
              : `${verbs[key]} ${text(v)}${key === "recipe" && fields.recipe_digest ? " (pinned version)" : ""}`,
        );
      }
    } else {
      rows.push(
        `${visibleText(key, true)}: ${key === "egress_expires_utc" && typeof value === "number" ? new Date(value * 1000).toLocaleString() : text(value)}`,
      );
    }
  };
  // Fields already spelled out by the kind's summary sentence above; full values stay in Technical details.
  const summarised: Record<string, string[]> = {
    publish: ["repo", "branch", "expected_head", "new_head"],
    egress: ["host", "port", "expiry"],
    "workspace-delete": ["size", "created_at", "identity", "disk_identity"],
  };
  Object.entries(parameters).forEach(([key, raw]) => {
    if (kind === "thaw" && key === "epoch") return;
    if (summarised[kind]?.includes(key)) return;
    if (kind === "template-edit" && key === "template") {
      try {
        const fields: unknown = JSON.parse(raw);
        if (!fields || typeof fields !== "object" || Array.isArray(fields) || !Object.keys(fields).length)
          throw new Error();
        for (const [field, value] of Object.entries(fields))
          rows.push(`Sets ${visibleText(field, true)} to ${text(value)}`);
      } catch {
        rows.push(`Template JSON: ${text(raw)}`);
      }
    } else if (kind === "change-set" && key === "canonical_diff") {
      try {
        const fields: unknown = JSON.parse(raw);
        if (!fields || typeof fields !== "object" || Array.isArray(fields)) throw new Error();
        for (const [field, value] of Object.entries(fields)) {
          if (["recipe_digest", "previous", "digest", "id"].includes(field)) continue;
          add(field, value, fields as Record<string, unknown>);
        }
      } catch {
        add(key, raw, parameters);
      }
    } else {
      add(key, raw, parameters);
    }
  });
  return (
    <ul className="parameter-summary">
      {rows.map((row) => (
        <li key={row}>
          <Icon
            name={
              row.startsWith("Allows outgoing")
                ? "arrow-right"
                : /^(Opens port|Grants|Ingress ports)/.test(row) ||
                    /^Guest Docker override: Enabled/.test(row)
                  ? "plus"
                  : "check"
            }
          />
          <span>{row}</span>
        </li>
      ))}
    </ul>
  );
}
