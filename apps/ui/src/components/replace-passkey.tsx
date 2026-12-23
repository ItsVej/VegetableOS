import { useEffect, useState } from "react";
import { ApiError, type Pending, request } from "@/lib/api";
import {
  config,
  createOwnerCredential,
  credentialJSON,
  saveCredentialId,
  signOperation,
  proveReplacement,
} from "@/lib/passkey";
import { when } from "@/lib/age";
import { Button } from "./ui/button";

type Candidate = { rp: string; origin: string; credential: { cred_id: string } };
type Machine = { node: string; name: string; role: string };
type Recovery = {
  candidate: Candidate;
  candidate_json: string;
  machines: Machine[];
  oldId: string;
  expires?: number;
};
const storage = "veg-passkey-replacement-v1";
const action = (body: object) => request("POST", "/owner/passkey", body);
function saved(): Recovery | null {
  try {
    const value = JSON.parse(localStorage.getItem(storage) || "null") as Recovery | null;
    return value &&
      typeof value.candidate_json === "string" &&
      typeof value.oldId === "string" &&
      value.oldId &&
      Array.isArray(value.machines) &&
      value.machines.every((m) => typeof m.node === "string" && typeof m.name === "string")
      ? value
      : null;
  } catch {
    return null;
  }
}
export function ReplacePasskey() {
  const [recovery, setRecovery] = useState<Recovery | null>(saved);
  const [keyIds, setKeyIds] = useState<Record<string, string>>({});
  const [cancel, setCancel] = useState<Pending | null>(null);
  const [archives, setArchives] = useState<
    { id: string; record: { candidate: Candidate; candidate_json: string; nodes: string[]; oldId: string } }[]
  >([]);
  const [pending, setPending] = useState<Pending | null>(null);
  const [states, setStates] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  // Whether the hub holds a replacement that was started earlier. Asked once, and only when this
  // browser has none of its own; nothing is offered to resume unless there is something to resume.
  // The hub answers null when nothing is in progress.
  const [resumable, setResumable] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: asked once, on arrival
  useEffect(() => {
    if (recovery) return;
    let live = true;
    void action({ action: "resume" })
      .then((value) => {
        const record = value as { oldId?: string; nodes?: string[] } | null;
        if (live) setResumable(!!record?.oldId && Array.isArray(record.nodes) && record.nodes.length > 0);
      })
      .catch(() => undefined);
    void action({ action: "archives" })
      .then((value) => {
        if (live && Array.isArray(value)) setArchives(value as typeof archives);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setMessage("");
    try {
      await fn();
    } catch (e) {
      setMessage(
        e instanceof ApiError && e.status === 403
          ? "Sign in again to continue; your replacement is saved."
          : String(e),
      );
    } finally {
      setBusy(false);
    }
  }
  async function prepare(record: Recovery) {
    const inventory = (await action({ action: "inventory" })) as Machine[];
    // The hub checks the same list before it finishes. A machine removed meanwhile is not on it.
    record = { ...record, machines: inventory };
    setRecovery(record);
    localStorage.setItem(storage, JSON.stringify(record));
    const remaining: string[] = [];
    const keys: Record<string, string> = {};
    const next: Record<string, string> = {};
    for (const machine of record.machines) {
      try {
        const pin = (await action({ action: "status", node: machine.node })) as Candidate;
        keys[machine.node] = pin.credential.cred_id;
        if (pin.credential.cred_id === record.candidate.credential.cred_id) {
          next[machine.node] = "New passkey confirmed";
          if (machine.role === "hub") saveCredentialId(record.candidate.credential.cred_id);
        } else {
          next[machine.node] = "Still trusts the old passkey";
          remaining.push(machine.node);
        }
      } catch {
        next[machine.node] = "Unreachable; key state unconfirmed. Keep both passkeys.";
        remaining.push(machine.node);
      }
    }
    setStates(next);
    setKeyIds(keys);
    if (!remaining.length) {
      setPending(null);
      setMessage(
        "Every machine trusts the new passkey. Sign in with it next time. The old passkey is refused.",
      );
      return;
    }
    const approval = (await action({
      action: "prepare",
      candidate: record.candidate,
      nodes: remaining.sort(),
    })) as Pending;
    if (
      approval.operation.kind !== "rotate-owner" ||
      approval.operation.node !== "batch" ||
      approval.operation.target !== "fleet" ||
      approval.operation.parameters.rp_id !== config.rpId ||
      approval.operation.parameters.origin !== config.origin ||
      approval.operation.parameters.nodes !== JSON.stringify(remaining.sort())
    )
      throw new Error("Replacement approval mismatch");
    record.expires = approval.operation.expires;
    localStorage.setItem(storage, JSON.stringify(record));
    setRecovery(record);
    setPending(approval);
  }
  async function start() {
    const machines = (await action({ action: "inventory" })) as Machine[];
    const hub = machines.find((m) => m.role === "hub");
    if (!hub) throw new Error("Hub unavailable");
    const current = (await action({ action: "status", node: hub.node })) as Candidate;
    const options = (await action({ action: "start" })) as {
      publicKey: Parameters<typeof createOwnerCredential>[0];
    };
    const response = credentialJSON(await createOwnerCredential(options.publicKey));
    const validated = (await action({ action: "candidate", response })) as {
      candidate: Candidate;
      candidate_json: string;
    };
    const candidate = JSON.parse(validated.candidate_json) as Candidate;
    if (
      candidate.credential.cred_id !== response.id ||
      candidate.rp !== config.rpId ||
      candidate.origin !== config.origin
    )
      throw new Error("Replacement origin mismatch");
    const record = {
      candidate,
      candidate_json: validated.candidate_json,
      machines,
      oldId: current.credential.cred_id,
    };
    // Public data only. Persist BEFORE any node can commit; failed storage stops the flow.
    localStorage.setItem(storage, JSON.stringify(record));
    setRecovery(record);
    await prepare(record);
  }
  async function approve() {
    if (!pending || !recovery) return;
    const new_assertion = await proveReplacement(pending, recovery.candidate_json);
    const selected = JSON.parse(pending.operation.parameters.nodes || "[]") as string[];
    const assertions: Record<string, Awaited<ReturnType<typeof signOperation>>> = {};
    for (const id of [...new Set(selected.map((node) => keyIds[node] || recovery.oldId))])
      assertions[id] = await signOperation(pending, id);
    setPending(null);
    for (const machine of [...recovery.machines].sort(
      (a, b) => Number(a.role === "hub") - Number(b.role === "hub"),
    )) {
      if (!selected.includes(machine.node)) continue;
      setStates((prev) => ({ ...prev, [machine.node]: "Replacing…" }));
      try {
        await action({
          action: "finish",
          node: machine.node,
          candidate: recovery.candidate,
          operation: pending.operation,
          assertion: assertions[keyIds[machine.node] || recovery.oldId],
          new_assertion,
        });
        setStates((prev) => ({ ...prev, [machine.node]: "New passkey confirmed" }));
        if (machine.role === "hub") saveCredentialId(recovery.candidate.credential.cred_id);
      } catch {
        setStates((prev) => ({
          ...prev,
          [machine.node]: "Result unconfirmed. Check status before retrying; keep both passkeys.",
        }));
      }
    }
    setMessage(
      "Check machine status to confirm the result. Retry remaining machines with the OLD passkey. Sign in with the new passkey if the hub was replaced. Other approvals may be refused while machines trust different keys; finish replacement first.",
    );
  }
  return (
    <section aria-label="Replace my passkey">
      <h2>Replace my passkey</h2>
      <p>
        Move to a new passkey, for example on a new phone. Keep both until every machine confirms the new one:
        a machine refuses the old passkey as soon as it switches.
      </p>
      {!recovery ? (
        <Button disabled={busy} onClick={() => void run(start)}>
          Create replacement passkey
        </Button>
      ) : (
        <>
          <ul>
            {recovery.machines.map((m) => (
              <li key={m.node}>
                {m.name} ({m.node}): {states[m.node] || "Not checked; keep both passkeys"}
              </li>
            ))}
          </ul>
          <Button disabled={busy} onClick={() => void run(() => prepare(recovery))}>
            Check status / retry remaining machines
          </Button>
          {recovery.machines.every((m) => states[m.node] === "New passkey confirmed") && (
            <Button
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  await action({ action: "complete" });
                  localStorage.removeItem(storage);
                  setRecovery(null);
                  setStates({});
                  setMessage("Replacement complete.");
                })
              }
            >
              Finish replacement
            </Button>
          )}
          <p>Keep this browser’s public recovery record until complete. It contains no private key.</p>
          <a
            download="passkey-recovery.json"
            href={`data:application/json;charset=utf-8,${encodeURIComponent(JSON.stringify(recovery))}`}
          >
            Export public recovery record
          </a>
        </>
      )}
      {!recovery && resumable && (
        <Button
          variant="outline"
          disabled={busy}
          onClick={() =>
            void run(async () => {
              const saved = (await action({ action: "resume" })) as {
                candidate: Candidate;
                candidate_json: string;
                nodes: string[];
                oldId: string;
              } | null;
              // Finished or archived on another device since this page offered it.
              if (!saved?.oldId || !saved.nodes?.length) {
                setResumable(false);
                setMessage("That replacement was finished or archived on another device.");
                return;
              }
              const inventory = (await action({ action: "inventory" })) as Machine[];
              const record = {
                candidate: saved.candidate,
                candidate_json: saved.candidate_json,
                oldId: saved.oldId,
                machines: saved.nodes.map(
                  (node) => inventory.find((m) => m.node === node) || { node, name: node, role: "node" },
                ),
              };
              localStorage.setItem(storage, JSON.stringify(record));
              setRecovery(record);
              await prepare(record);
            })
          }
        >
          Resume saved replacement
        </Button>
      )}
      {pending && (
        <div>
          <h3>Replace the owner passkey</h3>
          <p>
            Replace the owner passkey on {JSON.parse(pending.operation.parameters.nodes || "[]").length}{" "}
            machines. First confirm your NEW passkey, then sign with your CURRENT (old) passkey.
          </p>
          <ul>
            {recovery?.machines
              .filter((m) =>
                (JSON.parse(pending.operation.parameters.nodes || "[]") as string[]).includes(m.node),
              )
              .map((m) => (
                <li key={m.node}>{m.name}</li>
              ))}
          </ul>
          <p>New passkey: {recovery?.candidate.credential.cred_id.slice(0, 12)}…</p>
          <details>
            <summary>Exact signed details</summary>
            <dl>
              {Object.entries(pending.operation.parameters).map(([k, v]) => (
                <div key={k}>
                  <dt>{k}</dt>
                  <dd className="break-all">{v}</dd>
                </div>
              ))}
            </dl>
          </details>
          <Button disabled={busy} onClick={() => void run(approve)}>
            Approve replacement with current passkey
          </Button>
        </div>
      )}
      {busy && <p role="status">Working…</p>}
      {recovery && (
        <>
          {recovery.expires && <p>Last batch expires {when(recovery.expires * 1000)}.</p>}
          <p>
            Abandoning keeps every machine’s current key and archives this public record. It never rolls a
            machine back. Wait until the last batch expires, then confirm with the hub’s current passkey.
            Machines whose current key you lost require console recovery.
          </p>
          <Button
            disabled={busy}
            onClick={() =>
              void run(async () => setCancel((await action({ action: "cancel-prepare" })) as Pending))
            }
          >
            Abandon this replacement
          </Button>
        </>
      )}
      {cancel && (
        <section aria-label="Confirm abandonment">
          <h3>Archive this replacement without changing any keys</h3>
          <Button
            disabled={busy}
            onClick={() =>
              void run(async () => {
                if (cancel.operation.kind !== "cancel-owner-rotation" || !recovery)
                  throw new Error("Abandonment mismatch");
                const hub = recovery.machines.find((m) => m.role === "hub");
                if (!hub) throw new Error("Hub unavailable");
                const pin = (await action({ action: "status", node: hub.node })) as Candidate;
                const assertion = await signOperation(cancel, pin.credential.cred_id);
                await action({ action: "cancel", operation: cancel.operation, assertion });
                localStorage.removeItem(storage);
                setRecovery(null);
                setResumable(false);
                setPending(null);
                setCancel(null);
                setStates({});
                void action({ action: "archives" })
                  .then((value) => Array.isArray(value) && setArchives(value as typeof archives))
                  .catch(() => undefined);
                setMessage(
                  "Replacement archived. All machine keys remain as they were. Keep both passkeys to resume later.",
                );
              })
            }
          >
            Confirm archive with current hub passkey
          </Button>
        </section>
      )}
      {(recovery || pending) && (
        <Button
          disabled={busy}
          variant="outline"
          onClick={() => {
            localStorage.removeItem(storage);
            // The hub still holds what this browser just forgot.
            setResumable(true);
            setRecovery(null);
            setPending(null);
            setCancel(null);
            setStates({});
          }}
        >
          Discard this browser’s cached view
        </Button>
      )}
      {!recovery &&
        archives.map((item) => (
          <Button
            key={item.id}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await action({ action: "restore", id: item.id });
                const inventory = (await action({ action: "inventory" })) as Machine[];
                const record = {
                  candidate: item.record.candidate,
                  candidate_json: item.record.candidate_json,
                  oldId: item.record.oldId,
                  machines: item.record.nodes.map(
                    (node) => inventory.find((m) => m.node === node) || { node, name: node, role: "node" },
                  ),
                };
                setRecovery(record);
                await prepare(record);
              })
            }
          >
            Resume archived passkey {item.record.candidate.credential.cred_id.slice(0, 12)}
          </Button>
        ))}
      <p role="status">{message}</p>
      {!recovery && (
        <p className="help">
          Lost your passkey? A signed-in browser cannot replace it. Run <code>veg owner recover</code> on the
          computer you set up your fleet with. Your machines and workspaces stay as they are.
        </p>
      )}
    </section>
  );
}
