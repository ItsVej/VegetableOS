import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { request } from "@/lib/api";
import { T3Login } from "./t3-login";
import { Button } from "./ui/button";

const risks = [
  "Any process in this workspace can run cloudflared with an attacker tunnel token over TCP 7844, opening a bidirectional internet channel and effectively ending egress-allowlist protection for this workspace.",
  "The T3 hosts are not bound to your account. While T3 Connect is enabled, github.com accepts writes with guest-supplied credentials; during the one-hour install window, api.github.com and registry.npmjs.org do too.",
  "Use a dedicated T3 account for the fleet. A compromised workspace can list devices and environments, unlink or untunnel them, and link attacker environments to your apps. It cannot drive other environments according to the upstream T3 source reading on 2026-11-03; this was not independently verified.",
];

export function T3Connect({
  node,
  workspace,
  enabled,
}: {
  node: string;
  workspace: string;
  enabled: boolean;
}) {
  const client = useQueryClient();
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [prepared, setPrepared] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const opened = useRef(false);
  useEffect(() => {
    // Focus moves into the confirmation, and back to the opener once it is enabled again.
    if (confirming) {
      opened.current = true;
      heading.current?.focus();
    } else if (opened.current) {
      opened.current = false;
      opener.current?.focus();
    }
  }, [confirming]);
  async function connect() {
    setBusy(true);
    try {
      await request("POST", `/owner/nodes/${encodeURIComponent(node)}/t3-connect`, {
        workspace,
        enabled: !enabled,
      });
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setPrepared(true);
      setMessage("Review T3 Connect in Approvals. Approval stops this workspace; start it again afterwards.");
    } catch {
      setPrepared(false);
      setMessage("T3 Connect could not be prepared. No approval was granted.");
    } finally {
      setBusy(false);
      setConfirming(false);
    }
  }
  const verb = enabled ? "Disable" : "Enable";
  return (
    <div className="t3-connect">
      <div className="settings-row">
        <div>
          <strong>{enabled ? "On" : "Off"}</strong>
          <p>
            {enabled
              ? "This workspace runs the T3 tunnel for T3 mobile and remote sessions."
              : "Turn it on to reach this workspace from T3 mobile. Needs your passkey."}
          </p>
        </div>
        <Button
          ref={opener}
          type="button"
          variant="outline"
          disabled={busy || confirming}
          aria-expanded={confirming}
          onClick={() => {
            setMessage("");
            setConfirming(true);
          }}
        >
          {verb} T3 Connect
        </Button>
      </div>
      {confirming && (
        <fieldset className="confirm" aria-labelledby="t3-connect-confirm-title">
          <h3 id="t3-connect-confirm-title" ref={heading} tabIndex={-1}>
            Before you {verb.toLowerCase()} T3 Connect
          </h3>
          {enabled ? (
            <p>
              Disabling removes the T3 Connect network exceptions. Revoke the T3 login separately in your T3
              account. Approval stops the workspace; start it again afterwards.
            </p>
          ) : (
            <p>Approval widens what this workspace can reach. Read this first:</p>
          )}
          {!enabled && (
            <ul className="risk-list">
              {risks.map((risk) => (
                <li key={risk.slice(0, 24)}>{risk}</li>
              ))}
            </ul>
          )}
          <div className="confirm-actions">
            <Button type="button" disabled={busy} onClick={() => void connect()}>
              {busy ? "Preparing…" : "Request approval"}
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={() => setConfirming(false)}>
              Cancel
            </Button>
          </div>
        </fieldset>
      )}
      {message && (
        <p role="status" className="help">
          {message}
          {prepared && (
            <>
              {" "}
              <a href="/approvals" className="inline-link">
                Review in Approvals
              </a>
            </>
          )}
        </p>
      )}
      {enabled && <T3Login node={node} workspace={workspace} />}
      {enabled && (
        <details className="disclosure">
          <summary>Do it yourself instead</summary>
          <div className="disclosure-body">
            <p>After passkey approval, start the workspace again, then:</p>
            <ol className="plain-list">
              <li>SSH or T3 Code into the workspace.</li>
              <li>
                Install T3 if needed: <code>curl -fsSL https://t3.codes/install.sh | sh</code> (download
                access expires after one hour).
              </li>
              <li>
                Run <code>t3 connect login --headless</code> and approve the device code in your browser.
              </li>
              <li>
                Run <code>t3 up --connect</code> to start the background service.
              </li>
            </ol>
          </div>
        </details>
      )}
      <details className="disclosure">
        <summary>Risks</summary>
        <div className="disclosure-body">
          <ul className="risk-list">
            {risks.map((risk) => (
              <li key={risk.slice(0, 24)}>{risk}</li>
            ))}
          </ul>
        </div>
      </details>
    </div>
  );
}
