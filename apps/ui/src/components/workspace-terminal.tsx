import { Link } from "@tanstack/react-router";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import type { SessionStatus } from "@/lib/terminal-session";
import { normalizeHostKey } from "@/lib/terminal";
import { Button } from "./ui/button";
import { useWorkspace } from "./workspace-page";

const GuestTerminal = lazy(() => import("./guest-terminal"));

type Connection = { id: number; hostKey?: string };
type Progress = { status: SessionStatus; message?: string };

const statusText = ({ status, message }: Progress) => {
  switch (status) {
    case "connecting":
      return "Connecting…";
    case "waiting":
      return message ?? "Waiting for the workspace to accept the connection…";
    case "open":
      return message ?? "Connected";
    case "closed":
      return message ?? "The session ended.";
  }
};

export function WorkspaceTerminalTab({
  node,
  workspace: name,
  kind,
}: {
  node: string;
  workspace: string;
  kind: "windows" | undefined;
}) {
  const { workspace, windows } = useWorkspace(node, name);
  const isWindows = kind === "windows";
  const selected = isWindows ? windows : workspace;
  const running = selected?.state === "Running";
  const [connection, setConnection] = useState<Connection>();
  const [progress, setProgress] = useState<Progress>({ status: "connecting" });
  const [note, setNote] = useState("");
  const [hostKeyText, setHostKeyText] = useState("");
  const [hostKeyError, setHostKeyError] = useState(false);
  const terminalAction = useRef<HTMLButtonElement>(null);
  const returnFocus = useCallback(() => terminalAction.current?.focus(), []);
  const live = connection !== undefined && progress.status !== "closed";

  useEffect(() => {
    if (selected && !running && connection) {
      setConnection(undefined);
      setNote("The workspace stopped, so the terminal was disconnected.");
    }
  }, [selected, running, connection]);

  if (!selected) return null;

  function connect() {
    let hostKey: string | undefined;
    if (isWindows && hostKeyText.trim()) {
      hostKey = normalizeHostKey(hostKeyText);
      setHostKeyError(!hostKey);
      if (!hostKey) return;
    }
    setNote("");
    setProgress({ status: "connecting" });
    setConnection((previous) => ({ id: (previous?.id ?? 0) + 1, ...(hostKey ? { hostKey } : {}) }));
  }
  function disconnect() {
    setConnection(undefined);
    setNote("Disconnected.");
  }

  return (
    <section className="panel" aria-labelledby="terminal-title">
      <div className="panel-head">
        <h2 id="terminal-title">Terminal</h2>
        <p>
          {isWindows
            ? "A PowerShell session in this Windows workspace, over SSH as veg."
            : "A shell inside this workspace, in your browser."}{" "}
          Leaving this page ends the session.
        </p>
      </div>
      {!running && (
        <p className="notice" role="status">
          <strong>This workspace is stopped.</strong> Start it first; you can connect once it is running.
        </p>
      )}
      <div className="terminal-bar">
        {live ? (
          <Button ref={terminalAction} type="button" variant="outline" onClick={disconnect}>
            Disconnect
          </Button>
        ) : (
          <Button ref={terminalAction} type="button" disabled={!running} onClick={connect}>
            {connection ? "Connect again" : "Connect terminal"}
          </Button>
        )}
        <p className="terminal-status" role="status">
          {connection ? statusText(progress) : note}
        </p>
      </div>
      {connection && (
        <Suspense fallback={<p role="status">Loading terminal…</p>}>
          <GuestTerminal
            key={connection.id}
            node={node}
            workspace={name}
            windows={isWindows}
            {...(connection.hostKey ? { hostKey: connection.hostKey } : {})}
            returnFocus={returnFocus}
            onStatus={(status, message) => setProgress({ status, ...(message ? { message } : {}) })}
          />
        </Suspense>
      )}
      {isWindows && (
        <details className="terminal-setup">
          <summary>Windows SSH recovery</summary>
          <WindowsSshSetup
            node={node}
            name={name}
            contextSupported={windows?.context_supported === true}
            value={hostKeyText}
            invalid={hostKeyError}
            locked={live}
            onChange={(value) => {
              setHostKeyText(value);
              setHostKeyError(false);
            }}
          />
        </details>
      )}
    </section>
  );
}

function WindowsSshSetup({
  node,
  name,
  contextSupported,
  value,
  invalid,
  locked,
  onChange,
}: {
  node: string;
  name: string;
  contextSupported: boolean;
  value: string;
  invalid: boolean;
  locked: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <div>
      <p>
        Canopy saved this workspace’s host key when it created the workspace, so the terminal connects without
        setup once Windows has finished its first sign-in. Use these steps only if SSH setup failed or the
        host key changed.
      </p>
      <ol>
        {contextSupported && (
          <li>
            To run SSH setup again, open the console from{" "}
            <Link
              to="/workspaces/$node/$workspace/setup"
              params={{ node, workspace: name }}
              search={{ kind: "windows" }}
              hash="windows-desktop"
            >
              Set up
            </Link>
            , open administrator PowerShell in the VEGINSTR drive and run this command.
            <pre>
              <code>{String.raw`powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\enable-ssh.ps1 -Background`}</code>
            </pre>
          </li>
        )}
        <li>
          Print the host public key in the graphical console.
          <pre>
            <code>{String.raw`Get-Content C:\ProgramData\ssh\ssh_host_ed25519_key.pub`}</code>
          </pre>
        </li>
        <li>
          If the key changed, paste the single <code>ssh-ed25519</code> line below and connect. Canopy
          remembers it for this workspace.
        </li>
      </ol>
      <label htmlFor="windows-host-key">Windows host public key (Ed25519)</label>
      <textarea
        id="windows-host-key"
        className="mono"
        rows={2}
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="off"
        placeholder="ssh-ed25519 AAAA…"
        readOnly={locked}
        aria-invalid={invalid || undefined}
        aria-describedby={invalid ? "windows-host-key-error" : undefined}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
      {invalid && (
        <p id="windows-host-key-error" role="alert">
          Paste the Ed25519 host public key line starting with <code>ssh-ed25519</code>.
        </p>
      )}
    </div>
  );
}
