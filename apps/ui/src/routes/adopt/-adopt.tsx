import { when } from "@/lib/age";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { ApiError, type Pending, request } from "@/lib/api";
import { hex } from "@/lib/approval";
import { saveCredentialId, signOperation } from "@/lib/passkey";

type Machine = {
  fingerprint: string;
  public_key: number[];
  state: string;
  model: string;
  disk_serial: string;
  name: string;
  address: string | null;
};
type PublicMachine = {
  fingerprint: string;
  name: string;
  hostname: string;
  model: string;
  disk_serial: string;
  node_id: string;
  owner_ssh_keys: string[];
};
type Stick = {
  id: string;
  short_id: string;
  expires: number;
  cap: number;
  remaining: number;
  revoked: boolean;
};
type DeliveryResult = { status: "delivered" | "failed" | "waiting" | "unknown"; reason?: string };
type Batch = Pending & { machines: Record<string, PublicMachine>; envelope_sizes: Record<string, number> };
export const names = [
  "Carrot 🥕",
  "Corn 🌽",
  "Aubergine 🍆",
  "Broccoli 🥦",
  "Garlic 🧄",
  "Onion 🧅",
  "Potato 🥔",
  "Cucumber 🥒",
  "Leafy 🥬",
  "Tomato 🍅",
  "Mushroom 🍄",
  "Pea 🫛",
  "Pepper 🌶️",
  "Pumpkin 🎃",
];
export function suggestions(used: string[]) {
  return names.filter((n) => !used.includes(n.split(" ")[0] ?? n));
}
export const MAX_BATCH = 1024;
export function validSelection(selected: Record<string, string>, existing: Record<string, string> = {}) {
  return (
    new Set(Object.values(selected).map((n) => n.toLowerCase())).size === Object.keys(selected).length &&
    Object.entries(existing).every(
      ([fp, name]) =>
        fp in selected ||
        !Object.values(selected).some((n) => n.toLowerCase() === name.split(" ")[0]?.toLowerCase()),
    ) &&
    Object.keys(selected).length > 0 &&
    Object.keys(selected).length <= MAX_BATCH &&
    Object.values(selected).every((name) => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(name.toLowerCase()))
  );
}
export async function verifyBatch(batch: Batch, selected: string[]) {
  const op = batch.operation;
  if (
    selected.length === 0 ||
    selected.length > MAX_BATCH ||
    op.kind !== "adopt" ||
    op.node !== "batch" ||
    op.target !== "fleet" ||
    Object.keys(op.parameters).sort().join() !== [...selected].sort().join() ||
    Object.keys(batch.machines).sort().join() !== [...selected].sort().join()
  )
    throw new Error("The selected machines changed. Start again.");
  for (const fp of selected) {
    const machine = batch.machines[fp];
    const size = batch.envelope_sizes?.[fp];
    if (!Number.isInteger(size) || (size ?? 0) <= 0 || (size ?? 0) > 192_000)
      throw new Error("Batch request size is too large to deliver");
    if (
      !machine ||
      machine.fingerprint !== fp ||
      !/^[a-f0-9]{64}$/.test(op.parameters[fp] ?? "") ||
      machine.node_id !== `node-${fp.slice(0, 58)}`
    )
      throw new Error("Unexpected public machine view");
  }
}
function PairingCode({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const [shown, setShown] = useState(false);
  return (
    <div>
      <label>
        Pairing code from the console
        <input
          type={shown ? "text" : "password"}
          autoComplete="off"
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      </label>
      <Button type="button" aria-pressed={shown} onClick={() => setShown(!shown)}>
        {shown ? "Hide" : "Show"} pairing code
      </Button>
      <p>
        64 hex characters; spaces between groups are allowed (abcd ef01 …). {value.replace(/\s/g, "").length}
        /64 characters
      </p>
    </div>
  );
}
export function Adoption({ credentialId }: { credentialId: string }) {
  const machines = useQuery({
    queryKey: ["adoption"],
    queryFn: () => request("GET", "/owner/adoption") as Promise<Machine[]>,
    refetchInterval: 15000,
    retry: false,
  });
  const [selected, setSelected] = useState<Record<string, string>>({});
  const [confirmed, setConfirmed] = useState<Record<string, boolean>>({});
  const [codes, setCodes] = useState<Record<string, string>>({});
  const [results, setResults] = useState<Record<string, DeliveryResult>>({});
  const [batch, setBatch] = useState<Batch | null>(null);
  const [address, setAddress] = useState("");
  const [manualCode, setManualCode] = useState("");
  const [fingerprint, setFingerprint] = useState("");
  const sticks = useQuery({
    queryKey: ["adoption-credentials"],
    queryFn: () => request("GET", "/owner/adoption/credentials") as Promise<Stick[]>,
    retry: false,
  });
  const [revokeId, setRevokeId] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setStatus("");
    setError("");
    try {
      await action();
    } catch (err) {
      setError(
        err instanceof ApiError
          ? ({
              400: "Adoption refused: invalid or expired approval. Review the machines again.",
              404: "The machine or stick credential no longer exists.",
              409: "Adoption refused: conflicting name, unavailable machine, or node rejection.",
            }[err.status] ?? err.message)
          : err instanceof Error
            ? err.message.includes("timed out or was not allowed") ||
              err.message.includes("w3.org") ||
              err.name === "NotAllowedError"
              ? "Passkey approval was cancelled or timed out. Please try again when ready."
              : err.message
            : "Adoption refused.",
      );
    } finally {
      setBusy(false);
    }
  }
  const rows = Array.isArray(machines.data)
    ? machines.data.filter(
        (m): m is Machine =>
          !!m &&
          [m.fingerprint, m.state, m.name, m.model, m.disk_serial].every((v) => typeof v === "string") &&
          /^[a-f0-9]{64}$/.test(m.fingerprint),
      )
    : [];
  useEffect(() => {
    if (rows.length !== 1) return;
    const machine = rows[0]!;
    if (!["Discovered", "Awaiting approval"].includes(machine.state)) return;
    setSelected((old) =>
      Object.keys(old).length
        ? old
        : { [machine.fingerprint]: machine.name || suggestions([])[0]!.split(" ")[0]! },
    );
  }, [rows.length, rows[0]]);
  const available = suggestions([...rows.map((m) => m.name), ...Object.values(selected)]);
  const ready =
    validSelection(selected, Object.fromEntries(rows.map((m) => [m.fingerprint, m.name]))) &&
    Object.keys(selected).every(
      (fp) =>
        confirmed[fp] &&
        ["Discovered", "Awaiting approval"].includes(rows.find((m) => m.fingerprint === fp)?.state ?? "") &&
        (rows.find((m) => m.fingerprint === fp)?.address === null ||
          /^[a-f0-9]{64}$/.test((codes[fp] ?? "").replace(/\s/g, ""))),
    );
  const reviewButton = (
    <Button
      disabled={busy || !ready}
      onClick={() =>
        run(async () => {
          const result = (await request("POST", "/owner/adoption/prepare", {
            machines: selected,
          })) as Batch;
          await verifyBatch(result, Object.keys(selected));
          for (const [fp, name] of Object.entries(selected)) {
            if (result.machines[fp]?.hostname !== name.split(" ")[0]?.toLowerCase())
              throw new Error("Hostname mismatch");
          }
          setBatch(result);
        })
      }
    >
      Review selected machines
    </Button>
  );
  return (
    <section id="adopt" aria-labelledby="adopt-title">
      <h2 id="adopt-title">
        Welcome a machine to your garden{" "}
        {rows.filter((m) => ["Discovered", "Awaiting approval"].includes(m.state)).length > 0 && (
          <span className="count">
            {rows.filter((m) => ["Discovered", "Awaiting approval"].includes(m.state)).length}
          </span>
        )}
      </h2>
      {machines.isPending && <p role="status">Looking for machines…</p>}
      {machines.error &&
        (machines.error instanceof ApiError && machines.error.status === 404 ? (
          <p className="muted">
            Adding machines isn’t set up on this hub: it was installed without a fleet profile. Install it
            from a fleet stick (veg iso personalize --fleet) to grow your garden.
          </p>
        ) : (
          <p role="alert">Machine list unavailable. Adoption remains blocked.</p>
        ))}
      {!machines.isPending && !machines.error && rows.length === 0 && (
        <p className="muted">No machines waiting. Boot one from your stick and it appears here.</p>
      )}
      {rows.length > 0 && (
        <p className="fingerprint-guidance">
          Compare the full fingerprint on the machine’s console. A discovered machine is unverified. Each
          machine checks your passkey before joining.
        </p>
      )}
      {rows.map((machine) => (
        <fieldset className="adoption-card" key={machine.fingerprint} disabled={busy}>
          <div className="adoption-card-head">
            <span className="machine-tile">
              <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
                <path d="M4 4h16v12H4zM2 20h20l-2-4H4z" />
              </svg>
            </span>
            <div>
              <h3>{machine.model || "New machine"}</h3>
              <p className="muted">Booted from your VegetableOS stick</p>
            </div>
            <span className="state-pill">
              {["Discovered", "Awaiting approval"].includes(machine.state)
                ? "Waiting for you"
                : machine.state}
            </span>
          </div>
          <details>
            <summary>Technical details</summary>
            <dl>
              <dt>Model</dt>
              <dd>{machine.model}</dd>
              <dt>Disk serial</dt>
              <dd>{machine.disk_serial}</dd>
              <dt>Fingerprint</dt>
              <dd className="break-all">{machine.fingerprint}</dd>
            </dl>
            {machine.fingerprint in selected && (
              <>
                {" "}
                <label>
                  Custom machine name
                  <input
                    value={selected[machine.fingerprint]}
                    onChange={(e) => {
                      setBatch(null);
                      setSelected({ ...selected, [machine.fingerprint]: e.target.value });
                    }}
                  />
                </label>
              </>
            )}
            {["Discovered", "Awaiting approval"].includes(machine.state) && (
              <Button
                variant="outline"
                onClick={() =>
                  run(async () => {
                    await request("POST", "/owner/adoption/forget", {
                      fingerprint: machine.fingerprint,
                    }).catch((e) => {
                      throw e instanceof ApiError && e.status === 409
                        ? new Error("This machine may have joined already. Remove it under Machines instead.")
                        : e;
                    });
                    setBatch(null);
                    setSelected((old) => {
                      const next = { ...old };
                      delete next[machine.fingerprint];
                      return next;
                    });
                    await machines.refetch();
                  })
                }
              >
                Forget this machine
              </Button>
            )}
          </details>
          {["Delivering", "Delivered"].includes(machine.state) && !results[machine.fingerprint] && (
            <p>Waiting for the machine to check in</p>
          )}
          {results[machine.fingerprint] &&
            machine.state !== "Ready" &&
            (results[machine.fingerprint]?.status !== "unknown" || machine.state === "Delivering") && (
              <p role="status">
                {results[machine.fingerprint]?.status === "failed"
                  ? `Delivery failed: ${results[machine.fingerprint]?.reason}`
                  : results[machine.fingerprint]?.status === "delivered"
                    ? "Approval delivered. Waiting for the machine to check in"
                    : results[machine.fingerprint]?.status === "unknown"
                      ? "Sent, but no reply came back. It may already be adopted; wait for it to check in. If it doesn’t, you can approve it again once this approval expires"
                      : "Approval queued. Waiting for the machine’s acknowledgement"}
              </p>
            )}
          {["Discovered", "Awaiting approval"].includes(machine.state) && (
            <>
              {rows.length > 1 && (
                <label>
                  <input
                    type="checkbox"
                    disabled={
                      busy ||
                      (!(machine.fingerprint in selected) && Object.keys(selected).length >= MAX_BATCH)
                    }
                    checked={machine.fingerprint in selected}
                    onChange={(e) => {
                      setBatch(null);
                      setSelected((old) => {
                        const next = { ...old };
                        if (e.target.checked)
                          next[machine.fingerprint] = machine.name || available[0]?.split(" ")[0] || "";
                        else delete next[machine.fingerprint];
                        return next;
                      });
                    }}
                  />{" "}
                  Select this machine
                </label>
              )}
              {machine.fingerprint in selected && (
                <>
                  <div className="adoption-name-row">
                    {" "}
                    <label>
                      Name it
                      <select
                        value={selected[machine.fingerprint]}
                        onChange={(e) => {
                          setBatch(null);
                          setSelected({ ...selected, [machine.fingerprint]: e.target.value });
                        }}
                      >
                        {Array.from(
                          new Set([selected[machine.fingerprint], ...available.map((n) => n.split(" ")[0])]),
                        ).map((n) => (
                          <option key={n} value={n}>
                            {n}
                          </option>
                        ))}
                      </select>
                    </label>
                    {rows.length === 1 && reviewButton}
                  </div>

                  <label>
                    <input
                      type="checkbox"
                      checked={confirmed[machine.fingerprint] ?? false}
                      onChange={(e) => {
                        setBatch(null);
                        setConfirmed({ ...confirmed, [machine.fingerprint]: e.target.checked });
                      }}
                    />{" "}
                    I compared this fingerprint with the machine’s console
                  </label>
                  {machine.address !== null && (
                    <PairingCode
                      value={codes[machine.fingerprint] ?? ""}
                      onChange={(value) => setCodes({ ...codes, [machine.fingerprint]: value })}
                    />
                  )}
                </>
              )}
            </>
          )}
        </fieldset>
      ))}
      <datalist id="machine-names">
        {available.map((n) => (
          <option key={n} value={n.split(" ")[0]}>
            {n}
          </option>
        ))}
      </datalist>
      {rows.length > 1 && reviewButton}
      {batch && (
        <div className="batch-review-card">
          <div className="batch-review-header">
            <h3>Review this batch</h3>
            <p className="muted">
              Exactly {Object.keys(batch.operation.parameters).length} selected machines. One passkey
              approval; each node verifies it.
            </p>
          </div>
          {Object.entries(batch.machines).map(([fp, machine]) => (
            <div key={fp} className="batch-machine-entry">
              <div className="batch-machine-header">
                <div className="batch-title-group">
                  <h4>{machine.name}</h4>
                  <span className="hostname-pill">{machine.hostname}</span>
                </div>
                <div className="batch-specs-strip">
                  <span className="spec-badge">
                    <span className="spec-key">Model</span>
                    <span className="spec-val">{machine.model}</span>
                  </span>
                  <span className="spec-badge">
                    <span className="spec-key">Disk</span>
                    <code className="spec-val">{machine.disk_serial}</code>
                  </span>
                </div>
              </div>
              <div className="batch-crypto-details">
                <div className="crypto-item">
                  <span className="crypto-label">Console Fingerprint</span>
                  <code className="crypto-code break-all">{fp}</code>
                </div>
                {machine.owner_ssh_keys?.length > 0 && (
                  <details className="key-details">
                    <summary>Owner SSH public keys ({machine.owner_ssh_keys.length})</summary>
                    <pre className="key-block break-all">{machine.owner_ssh_keys.join("\n")}</pre>
                  </details>
                )}
                <div className="crypto-item digest-item">
                  <p className="payload-approval-text">
                    Approve this machine identity, hostname, certificates and owner SSH public keys. The hub
                    encrypts the full provisioning payload directly to the node.
                  </p>
                  <div className="digest-row">
                    <span className="crypto-label">Hub-computed payload digest</span>
                    <code className="crypto-code break-all">{batch.operation.parameters[fp]}</code>
                  </div>
                </div>
              </div>
            </div>
          ))}
          <Button
            className="approve-passkey-button"
            disabled={busy || !ready}
            onClick={() =>
              run(async () => {
                await verifyBatch(batch, Object.keys(selected));
                const assertion = await signOperation(batch, credentialId);
                const delivery = (await request("POST", "/owner/adoption/deliver", {
                  id: hex(Uint8Array.from(batch.operation.id)),
                  assertion,
                  codes,
                })) as { results: Record<string, DeliveryResult> };
                saveCredentialId(assertion.id);
                setResults(delivery.results);
                setCodes({});
                setSelected({});
                setConfirmed({});
                setBatch(null);
                setStatus("Delivery attempts complete. See each machine’s result.");
                await machines.refetch();
              })
            }
          >
            Approve with passkey
          </Button>
        </div>
      )}
      <details className="adoption-options">
        <summary>Don’t see your machine? Enter a pairing code</summary>

        <Button variant="outline" disabled={busy} onClick={() => machines.refetch()}>
          Refresh machines
        </Button>
        <p>Choose an unused name or type your own. Here you are naming a machine.</p>
        <details>
          <summary>Find a machine manually (typed-code fallback)</summary>
          <p>Enter the console LAN address, fingerprint and pairing code when discovery is unavailable.</p>
          <label>
            Machine LAN address and port
            <input
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              placeholder="192.168.1.50:4761"
            />
          </label>
          <PairingCode value={manualCode} onChange={setManualCode} />
          <label>
            Console fingerprint
            <input value={fingerprint} onChange={(e) => setFingerprint(e.target.value)} />
          </label>
          <Button
            disabled={
              busy ||
              !/^[a-f0-9]{64}$/.test(manualCode.replace(/\s/g, "")) ||
              !/^[a-f0-9]{64}$/.test(fingerprint)
            }
            onClick={() =>
              run(async () => {
                await request("POST", "/owner/adoption/discover", {
                  address,
                  fingerprint,
                });
                setCodes((old) => ({ ...old, [fingerprint]: manualCode }));
                setManualCode("");
                await machines.refetch();
              })
            }
          >
            Find this machine
          </Button>
        </details>
        <details>
          <summary>Retire an installation stick</summary>
          {sticks.error && <p role="alert">Stick credentials unavailable.</p>}
          {(Array.isArray(sticks.data) ? sticks.data : [])
            .filter(
              (s) =>
                s &&
                typeof s.id === "string" &&
                typeof s.short_id === "string" &&
                typeof s.expires === "number" &&
                typeof s.remaining === "number" &&
                typeof s.cap === "number" &&
                typeof s.revoked === "boolean",
            )
            .map((stick) => (
              <div key={stick.id}>
                <p>
                  Stick {stick.short_id} · Expires {when(stick.expires * 1000)} ·{stick.remaining} uses left
                  out of {stick.cap} · {stick.revoked ? "Revoked" : "Active"}
                </p>
                <Button disabled={busy || stick.revoked} onClick={() => setRevokeId(stick.id)}>
                  Revoke {stick.short_id}
                </Button>
                {revokeId === stick.id && (
                  <fieldset aria-label="Confirm stick revocation">
                    <p>Revoke remaining uses of this stick? Existing machines are unchanged.</p>
                    <Button
                      disabled={busy}
                      onClick={() =>
                        run(async () => {
                          await request("POST", "/owner/adoption/revoke", { credential_id: stick.id });
                          setStatus("Remaining uses revoked. Existing machines are unchanged.");
                          setRevokeId(null);
                          await sticks.refetch();
                        })
                      }
                    >
                      Confirm revoke
                    </Button>
                    <Button onClick={() => setRevokeId(null)}>Cancel</Button>
                  </fieldset>
                )}
              </div>
            ))}
        </details>
      </details>
      {error && <p role="alert">{error}</p>}
      <p role="status">{status}</p>
    </section>
  );
}
