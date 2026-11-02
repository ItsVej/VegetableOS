import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardFooter, CardHeader } from "@/components/ui/card";
import type { Pending } from "@/lib/api";
import {
  hex,
  operationDigest,
  sortedParameters,
  validateOperation,
  verifiedChallenge,
  visibleText,
} from "@/lib/approval";
import { signOperation } from "@/lib/passkey";
export function ApprovalScreen({
  pending,
  credentialId,
  submit,
}: {
  pending: Pending;
  credentialId: string;
  submit: (assertion: unknown) => Promise<unknown>;
}) {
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
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  try {
    validateOperation(pending.operation);
  } catch {
    return <p role="alert">Invalid canonical operation. Refusing to sign.</p>;
  }
  const op = pending.operation;
  let egressExpiry: number | undefined;
  try {
    const diff = JSON.parse(op.parameters.canonical_diff ?? "null");
    if (typeof diff?.egress_expires_utc === "number") egressExpiry = diff.egress_expires_utc;
  } catch {
    /* Canonical parameters remain visible below. */
  }
  const hidden =
    [op.kind, op.node, op.target, ...Object.keys(op.parameters)].some((v) => visibleText(v, true) !== v) ||
    Object.values(op.parameters).some((v) => visibleText(v) !== v);
  async function approve() {
    setBusy(true);
    setError("");
    try {
      if (op.kind === "rotate-owner" && (!op.parameters.rp_id || !op.parameters.origin))
        throw new Error("New owner RP ID and origin are required");
      await verifiedChallenge(pending);
      const assertion = await signOperation(pending, credentialId);
      await submit(assertion);
      setDone(true);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Card>
      <CardHeader>
        <h3>Review canonical action</h3>
        <p>The destination bed verifies your passkey before acting. Review every field.</p>
      </CardHeader>
      <CardContent>
        {hidden && (
          <p role="note" className="unicode-warning">
            Warning: non-ASCII identifiers or invisible/control characters shown as Unicode escapes.
          </p>
        )}
        <dl className="operation">
          <dt>Action</dt>
          <dd>{visibleText(op.kind, true)}</dd>
          <dt>Destination bed</dt>
          <dd>{visibleText(op.node, true)}</dd>
          <dt>Target</dt>
          <dd>{visibleText(op.target, true)}</dd>
          {sortedParameters(op).map(([k, v]) => (
            <div key={k}>
              <dt>Parameter: {visibleText(k, true)}</dt>
              <dd>
                <pre>{visibleText(v)}</pre>
              </dd>
            </div>
          ))}
          {egressExpiry !== undefined && (
            <div>
              <dt>Egress grant expiry</dt>
              <dd>
                {new Date(egressExpiry * 1000).toLocaleString()} (local time). Existing shorter expiries are
                retained; active grants are not extended.
              </dd>
            </div>
          )}
          <dt>Single-use ID</dt>
          <dd>{op.id.map((x) => x.toString(16).padStart(2, "0")).join("")}</dd>
          <dt>Expires (Unix seconds)</dt>
          <dd>
            {op.expires} · {new Date(op.expires * 1000).toLocaleString()} (local time) ·{" "}
            {Math.max(0, (op.expires - now / 1000) / 60).toFixed(1)} minutes remaining
          </dd>
          <dt>
            {computed ? "Browser-computed digest (SHA-256)" : "Digest claimed by hub (not yet verified)"}
          </dt>
          <dd>{computed || pending.digest}</dd>
          {computed && computed !== pending.digest && (
            <dd role="alert">Digest mismatch. Refusing to sign.</dd>
          )}
        </dl>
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
        {op.kind === "restore" && (
          <p>Replanting restores local disk only. It cannot undo pushes, messages or spend.</p>
        )}
        {error && <p role="alert">{error}</p>}
        {done && <p role="status">Approval delivered. The bed is the authority.</p>}
      </CardContent>
      <CardFooter>
        <Button onClick={approve} disabled={busy || done}>
          {busy ? "Checking and signing…" : "Approve with passkey"}
        </Button>
      </CardFooter>
    </Card>
  );
}
