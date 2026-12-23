import { when } from "@/lib/age";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { CopyBlock } from "@/components/desktop-connection-guide";
import { Icon } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { ApiError, type Pending, request } from "@/lib/api";
import { hex } from "@/lib/approval";
import { adoptionQuery, type Joining, useMachines } from "@/lib/machines";
import { saveCredentialId, signOperation } from "@/lib/passkey";

type Machine = Joining;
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
const WAITING = ["Discovered", "Awaiting approval"];
const JOINING = ["Delivering", "Delivered"];
const HEX64 = /^[a-f0-9]{64}$/;
const hostname = (name: string) => name.split(" ")[0] ?? name;

function PairingCode({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const [shown, setShown] = useState(false);
  return (
    <div className="join-code">
      <label>
        Pairing code from its screen
        <input
          type={shown ? "text" : "password"}
          autoComplete="off"
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      </label>
      <Button type="button" variant="outline" size="sm" aria-pressed={shown} onClick={() => setShown(!shown)}>
        {shown ? "Hide" : "Show"} pairing code
      </Button>
      <p className="muted">
        64 characters; spaces between groups are fine. {value.replace(/\s/g, "").length}/64 characters
      </p>
    </div>
  );
}
/** All 64 characters, in groups of four so that the eye keeps its place. The text itself has no spaces. */
function Fingerprint({ value }: { value: string }) {
  return (
    <code className="fingerprint">
      {(value.match(/.{4}/g) ?? []).map((group, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the groups of one fingerprint never reorder
        <span key={i}>{group}</span>
      ))}
    </code>
  );
}
function refusal(err: unknown) {
  if (err instanceof ApiError)
    return (
      {
        400: "Could not add this machine: the approval was not valid or took too long. Try again.",
        404: "This machine or stick is no longer known to your hub.",
        409: "That machine is not connected right now. Check that it is switched on, then try again.",
      }[err.status] ?? err.message
    );
  if (!(err instanceof Error)) return "Could not add this machine.";
  return err.message.includes("timed out or was not allowed") ||
    err.message.includes("w3.org") ||
    err.name === "NotAllowedError"
    ? "Your passkey was not used. Try again when you are ready."
    : err.message;
}

export function Adoption({ credentialId }: { credentialId: string }) {
  const machines = useQuery({ ...adoptionQuery, refetchInterval: 15000 });
  const [chosen, setChosen] = useState<Record<string, string>>({});
  const [confirmed, setConfirmed] = useState<Record<string, boolean>>({});
  const [codes, setCodes] = useState<Record<string, string>>({});
  const [results, setResults] = useState<Record<string, DeliveryResult>>({});
  // A browser that wants a fresh press before it shows the passkey sheet.
  const [prepared, setPrepared] = useState<Batch | null>(null);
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
      setPrepared(null);
      setError(refusal(err));
    } finally {
      setBusy(false);
    }
  }
  const rows = Array.isArray(machines.data)
    ? machines.data.filter(
        (m): m is Machine =>
          !!m &&
          [m.fingerprint, m.state, m.name, m.model, m.disk_serial].every((v) => typeof v === "string") &&
          HEX64.test(m.fingerprint),
      )
    : [];
  // The hub's own machine was never let in by anyone, so only the machine list knows its name.
  const garden = Object.fromEntries((useMachines().data ?? []).map((m) => [m.node, m.name ?? ""]));
  const waiting = rows.filter((m) => WAITING.includes(m.state));
  // Machines already in the garden are on the list above. Here: the ones on their way in, and the
  // ones this page just let in.
  const shown = rows.filter(
    (m) => WAITING.includes(m.state) || JOINING.includes(m.state) || m.fingerprint in results,
  );
  // Each waiting machine gets a name nobody has: its own, the owner's choice, or the next free one.
  const names: Record<string, string> = {};
  for (const machine of waiting) {
    const taken = [...rows.map((m) => m.name), ...Object.values(garden), ...Object.values(names)];
    names[machine.fingerprint] =
      chosen[machine.fingerprint] ?? (machine.name || hostname(suggestions(taken)[0] ?? ""));
  }
  const inGarden = [
    ...rows.filter((m) => !WAITING.includes(m.state)).map((m) => m.name),
    ...Object.values(garden),
  ].map((name) => hostname(name).toLowerCase());
  const taken = (fp: string) => {
    const name = (names[fp] ?? "").toLowerCase();
    return (
      inGarden.includes(name) ||
      waiting.some((m) => m.fingerprint !== fp && (names[m.fingerprint] ?? "").toLowerCase() === name)
    );
  };
  const free = suggestions([
    ...rows.map((m) => m.name),
    ...Object.values(garden),
    ...Object.values(names),
  ]).map(hostname);
  const selected = Object.fromEntries(
    waiting.filter((m) => confirmed[m.fingerprint]).map((m) => [m.fingerprint, names[m.fingerprint] ?? ""]),
  );
  const count = Object.keys(selected).length;
  const ready =
    validSelection(selected, {
      ...garden,
      ...Object.fromEntries(rows.map((m) => [m.fingerprint, m.name])),
    }) &&
    waiting.every(
      (m) =>
        !(m.fingerprint in selected) ||
        m.address === null ||
        HEX64.test((codes[m.fingerprint] ?? "").replace(/\s/g, "")),
    );
  const change = (update: () => void) => {
    setPrepared(null);
    setError("");
    update();
  };
  async function deliver(batch: Batch) {
    await verifyBatch(batch, Object.keys(selected));
    const assertion = await signOperation(batch, credentialId);
    const delivery = (await request("POST", "/owner/adoption/deliver", {
      id: hex(Uint8Array.from(batch.operation.id)),
      assertion,
      codes,
    })) as { results: Record<string, DeliveryResult> };
    saveCredentialId(assertion.id);
    setResults((old) => ({ ...old, ...delivery.results }));
    setCodes({});
    setChosen({});
    setConfirmed({});
    setPrepared(null);
    await machines.refetch();
  }
  /** One press: the hub prepares what each machine will receive, this page checks it, the passkey signs. */
  const approve = () =>
    run(async () => {
      if (prepared) return deliver(prepared);
      const batch = (await request("POST", "/owner/adoption/prepare", { machines: selected })) as Batch;
      await verifyBatch(batch, Object.keys(selected));
      for (const [fp, name] of Object.entries(selected))
        if (batch.machines[fp]?.hostname !== hostname(name).toLowerCase())
          throw new Error("Your hub prepared a different name than the one you chose. Start again.");
      if (navigator.userActivation?.isActive === false) return setPrepared(batch);
      await deliver(batch);
    });
  const approveButton = (
    <Button className="join-approve" disabled={busy || !ready} onClick={approve}>
      {count > 1 ? `Approve ${count} machines with passkey` : "Approve with passkey"}
    </Button>
  );
  const setupMissing = machines.error instanceof ApiError && machines.error.status === 404;
  return (
    <section id="adopt" aria-labelledby="adopt-title">
      <h2 id="adopt-title">
        Add a machine to your garden {waiting.length > 0 && <span className="count">{waiting.length}</span>}
      </h2>
      {machines.isPending && <p role="status">Looking for machines…</p>}
      {machines.error &&
        (setupMissing ? (
          <p className="muted">
            This hub was installed for a single machine, so others cannot join it. Install it again from a
            fleet stick (<code>veg iso personalize --fleet</code>) to grow your garden.
          </p>
        ) : (
          <p role="alert">Canopy could not ask your hub which machines are waiting. Try again shortly.</p>
        ))}
      {shown.map((machine) => {
        const fp = machine.fingerprint;
        const result = results[fp];
        const name = machine.name || names[fp] || "This machine";
        return (
          <fieldset className="join-card" key={fp} disabled={busy}>
            {WAITING.includes(machine.state) ? (
              <>
                <h3>
                  <strong>{machine.model || "A new machine"}</strong> wants to join
                </h3>
                <p className="muted">
                  {machine.address === null
                    ? "It started from your VegetableOS stick. Compare this fingerprint with the one on its screen."
                    : "Found on your network, and not verified yet. Compare this fingerprint with the one on its screen."}
                </p>
                {result?.status === "failed" && (
                  <p role="status" className="join-failed">
                    Could not add this machine: {result.reason}
                  </p>
                )}
                <Fingerprint value={fp} />
                <label className="join-check">
                  <input
                    type="checkbox"
                    checked={confirmed[fp] ?? false}
                    onChange={(e) => change(() => setConfirmed({ ...confirmed, [fp]: e.target.checked }))}
                  />
                  The fingerprint on its screen is the same
                </label>
                {machine.address !== null && confirmed[fp] && (
                  <PairingCode
                    value={codes[fp] ?? ""}
                    onChange={(value) => setCodes({ ...codes, [fp]: value })}
                  />
                )}
                <label className="join-name">
                  Name
                  <select
                    value={names[fp]}
                    onChange={(e) => change(() => setChosen({ ...chosen, [fp]: e.target.value }))}
                  >
                    {Array.from(new Set([names[fp] ?? "", ...free])).map((n) => (
                      <option key={n} value={n}>
                        {n}
                      </option>
                    ))}
                  </select>
                </label>
                {taken(fp) && (
                  <p role="alert" className="join-failed">
                    {names[fp]} is already in your garden. Choose another name.
                  </p>
                )}
                {waiting.length === 1 && approveButton}
                <details>
                  <summary>Technical details</summary>
                  <dl>
                    <dt>Model</dt>
                    <dd>{machine.model}</dd>
                    <dt>Disk serial</dt>
                    <dd>{machine.disk_serial}</dd>
                  </dl>
                  <label>
                    A name of your own
                    <input
                      value={names[fp]}
                      onChange={(e) => change(() => setChosen({ ...chosen, [fp]: e.target.value }))}
                    />
                  </label>
                  <p className="muted">Lower-case letters, digits and hyphens.</p>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() =>
                      run(async () => {
                        await request("POST", "/owner/adoption/forget", { fingerprint: fp }).catch((e) => {
                          throw e instanceof ApiError && e.status === 409
                            ? new Error(
                                "This machine may have joined already. Remove it from the list above instead.",
                              )
                            : e;
                        });
                        setPrepared(null);
                        await machines.refetch();
                      })
                    }
                  >
                    Forget this machine
                  </Button>
                </details>
              </>
            ) : machine.state === "Ready" ? (
              <p role="status" className="join-done">
                <Icon name="check" />
                <span>
                  <strong>{name}</strong> is in your garden.
                </span>
                <Button asChild variant="outline" size="sm">
                  <a href="/workspaces">New workspace</a>
                </Button>
              </p>
            ) : (
              <>
                <h3>
                  <strong>{name}</strong>
                </h3>
                <p role="status">
                  {result?.status === "failed"
                    ? `Could not add this machine: ${result.reason}`
                    : result?.status === "unknown" && machine.state === "Delivering"
                      ? "Sent, but no answer came back. It may have joined already; wait for it to appear. If it does not, approve it again once this approval has expired."
                      : result?.status === "waiting"
                        ? "Approved. It joins as soon as it picks the approval up."
                        : "Joining…"}
                </p>
              </>
            )}
          </fieldset>
        );
      })}
      {/* One button for several cards: say what wakes it. */}
      {waiting.length > 1 && count === 0 && (
        <p className="muted join-hint">Tick the fingerprint of each machine you want to add.</p>
      )}
      {waiting.length > 1 && approveButton}
      {prepared && !busy && <p role="status">Press once more to use your passkey.</p>}
      {error && <p role="alert">{error}</p>}
      <p role="status">{status}</p>
      {!machines.isPending && !machines.error && waiting.length === 0 && (
        <ol className="join-steps">
          <li>
            On the computer where you set up your hub, make a USB stick:
            <CopyBlock text="veg iso add" label="Copy" onError={setError} />
          </li>
          <li>Start the spare PC from that stick. VegetableOS replaces everything on it.</li>
          <li>It appears here. Approve it with your passkey.</li>
        </ol>
      )}
      {!setupMissing && (
        <details className="adoption-options">
          <summary>Don’t see your machine?</summary>
          <Button variant="outline" size="sm" disabled={busy} onClick={() => machines.refetch()}>
            Look again
          </Button>
          <details>
            <summary>Find it by its address</summary>
            <p>Its screen shows an address, a fingerprint and a pairing code. Type them here.</p>
            <label>
              Address and port
              <input
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                placeholder="192.168.1.50:4761"
              />
            </label>
            <PairingCode value={manualCode} onChange={setManualCode} />
            <label>
              Fingerprint
              <input value={fingerprint} onChange={(e) => setFingerprint(e.target.value)} />
            </label>
            <Button
              disabled={busy || !HEX64.test(manualCode.replace(/\s/g, "")) || !HEX64.test(fingerprint)}
              onClick={() =>
                run(async () => {
                  await request("POST", "/owner/adoption/discover", { address, fingerprint });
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
            {sticks.error && (
              <p role="alert">Canopy could not ask your hub for its sticks. Try again shortly.</p>
            )}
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
                    Stick {stick.short_id} · Expires {when(stick.expires * 1000)} · {stick.remaining} of{" "}
                    {stick.cap} uses left · {stick.revoked ? "Revoked" : "Active"}
                  </p>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={busy || stick.revoked}
                    onClick={() => setRevokeId(stick.id)}
                  >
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
                      <Button variant="outline" onClick={() => setRevokeId(null)}>
                        Cancel
                      </Button>
                    </fieldset>
                  )}
                </div>
              ))}
          </details>
        </details>
      )}
    </section>
  );
}
