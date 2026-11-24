import { type ReactNode, useEffect, useRef, useState } from "react";
import { Icon } from "./shell";
import { T3Login } from "./t3-login";
import { T3Connect } from "./t3-connect";
import { Button } from "./ui/button";

export interface DesktopConnectionGuideProps {
  workspaceName: string;
  node?: string | undefined;
  enabled?: boolean;
}

const FIRST_PROMPT = "List files and summarize this workspace without changing files.";

export function CopyBlock({
  text,
  label,
  copiedLabel = "Copied",
  onError,
  prompt = false,
}: {
  text: string;
  label: string;
  copiedLabel?: string;
  onError: (message: string) => void;
  prompt?: boolean;
}) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async () => {
    onError("");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 2000);
    } catch {
      onError("Could not copy automatically. Select the text to copy manually.");
    }
  };
  return (
    <div className="copy-block" data-kind={prompt ? "prompt" : "code"}>
      {prompt ? <q>{text}</q> : <code>{text}</code>}
      <Button type="button" variant="outline" size="sm" onClick={() => void copy()}>
        {copied ? copiedLabel : label}
      </Button>
      <span className="sr-only" role="status" aria-live="polite">
        {copied ? `${label}: ${copiedLabel}` : ""}
      </span>
    </div>
  );
}

export function SshConnectionGuide({ workspaceName }: DesktopConnectionGuideProps) {
  const [clipboardError, setClipboardError] = useState("");

  if (!/^[a-z]([a-z0-9-]{0,38}[a-z0-9])?$/.test(workspaceName)) {
    return (
      <p role="alert">
        This workspace name cannot be used in a setup command. Refresh Workspaces and check the selected
        workspace.
      </p>
    );
  }

  const installCmd = `veg workspace ssh-config ${workspaceName} --write`;
  const uninstallCmd = `veg workspace ssh-config ${workspaceName} --uninstall`;
  const hostAlias = `veg-workspace-${workspaceName}`;

  return (
    <div className="connection-guide">
      <p className="lead">
        T3 Code runs on your own computer and connects to this workspace over SSH. Nothing runs in this
        browser.
      </p>
      <ol className="steps">
        <li>
          <span className="step-number" aria-hidden="true">
            1
          </span>
          <div className="step-body">
            <h3>Run one command on your computer</h3>
            <CopyBlock text={installCmd} label="Copy command" onError={setClipboardError} />
            <p className="help">
              Needs the <code>veg</code> CLI and <code>cloudflared</code>. The command checks and tells you
              what is missing.
            </p>
          </div>
        </li>
        <li id="connect">
          <span className="step-number" aria-hidden="true">
            2
          </span>
          <div className="step-body">
            <h3>Open T3 Code</h3>
            <p>
              Choose <strong>Remote</strong>, then <strong>SSH</strong>, and pick this host:
            </p>
            <CopyBlock
              text={hostAlias}
              label="Copy host"
              copiedLabel="Host copied"
              onError={setClipboardError}
            />
          </div>
        </li>
        <li>
          <span className="step-number" aria-hidden="true">
            3
          </span>
          <div className="step-body">
            <h3>Try a first prompt</h3>
            <p>
              Open the <code>/workspace</code> folder and start with something that changes nothing:
            </p>
            <CopyBlock text={FIRST_PROMPT} label="Copy prompt" onError={setClipboardError} prompt />
          </div>
        </li>
      </ol>
      {clipboardError && (
        <p role="alert" className="help">
          {clipboardError}
        </p>
      )}

      <details className="disclosure">
        <summary>
          <Icon name="shield" />
          Security and troubleshooting
        </summary>
        <div className="disclosure-body">
          <h4>Check the fingerprints</h4>
          <ul>
            <li>If Cloudflare Access opens a browser window, sign in with your owner email to continue.</li>
            <li>
              During initial hub setup, compare the hub’s SSH fingerprint with the one on its physical console
              greeting. If it is unavailable or does not match, cancel the connection.
            </li>
            <li>
              The command pins the workspace VM’s SSH host keys through your verified hub connection. No
              workspace fingerprint prompt is needed. If a workspace is recreated, rerun the command: it
              reports the old and new fingerprints and updates the keys from the trusted hub. See the{" "}
              <a href="https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/t3-code.md#owner-setup">
                VegetableOS connection runbook
              </a>
              .
            </li>
          </ul>
          <h4>Keep these rules</h4>
          <ul>
            <li>
              Never disable SSH host-key checking, never silently accept a changed fingerprint, and never
              forward SSH agents or copy owner private keys into guests.
            </li>
            <li>
              Model sign-ins stay on the hub. Do not copy owner private keys or cloud credentials into the
              workspace; use the shared workspace SSH key or <code>gh auth login</code> for Git.
            </li>
          </ul>
          <h4>Remove the configuration later</h4>
          <p>To take this workspace out of your SSH config, run:</p>
          <CopyBlock text={uninstallCmd} label="Copy uninstall command" onError={setClipboardError} />
          <h4>T3 Code documentation</h4>
          <ul className="doc-links">
            <li>
              <a
                href="https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md"
                target="_blank"
                rel="noreferrer"
              >
                T3 Code Install Guide
              </a>
            </li>
            <li>
              <a
                href="https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md"
                target="_blank"
                rel="noreferrer"
              >
                T3 Code Remote Access Guide
              </a>
            </li>
            <li>
              <a
                href="https://github.com/pingdotgg/t3code/releases/tag/v0.1.11"
                target="_blank"
                rel="noreferrer"
              >
                T3 Code Release v0.1.11
              </a>
            </li>
          </ul>
        </div>
      </details>
    </div>
  );
}

export function DesktopConnectionGuide({
  workspaceName,
  node,
  enabled = false,
}: DesktopConnectionGuideProps) {
  if (!/^[a-z]([a-z0-9-]{0,38}[a-z0-9])?$/.test(workspaceName)) {
    return <p role="alert">This workspace name cannot be used in a setup command.</p>;
  }
  return (
    <div className="connection-guide">
      <ol className="steps">
        <li data-step={enabled ? "done" : "active"}>
          <span className="step-number" aria-hidden="true">
            1
          </span>
          <div className="step-body">
            <h3>Allow T3 Connect</h3>
            {node ? (
              <T3Connect node={node} workspace={workspaceName} enabled={enabled} />
            ) : (
              <p>Allow T3 Connect from this workspace’s Set up tab.</p>
            )}
          </div>
        </li>
        <li data-step={enabled ? "active" : undefined}>
          <span className="step-number" aria-hidden="true">
            2
          </span>
          <div className="step-body">
            <h3>Sign in to T3</h3>
            {enabled && node ? (
              <T3Login node={node} workspace={workspaceName} />
            ) : (
              <p>After T3 Connect is allowed, sign in here. Canopy installs T3 and starts it for you.</p>
            )}
          </div>
        </li>
        <li>
          <span className="step-number" aria-hidden="true">
            3
          </span>
          <OpenT3Environment> If it shows offline, sign in again in step 2.</OpenT3Environment>
        </li>
      </ol>
      <details className="disclosure">
        <summary>Connect over SSH instead</summary>
        <SshConnectionGuide workspaceName={workspaceName} />
      </details>
    </div>
  );
}

function OpenT3Environment({ children }: { children: ReactNode }) {
  return (
    <div className="step-body">
      <h3>Open from T3 Code or mobile</h3>
      <p>
        Sign in to the same T3 account in the T3 Code app or mobile, then select this workspace’s environment.
        {children}
      </p>
    </div>
  );
}

export function WindowsConnectionGuide() {
  return (
    <div className="connection-guide" id="connect">
      <ol className="steps">
        <li data-step="active">
          <span className="step-number" aria-hidden="true">
            1
          </span>
          <div className="step-body">
            <h3>Install T3 Code</h3>
            <p>
              <a href="#windows-desktop">Open the Windows desktop</a> and double-click{" "}
              <strong>Set up T3 Code</strong>. Keep internet access enabled in the Network tab while using T3
              Connect.
            </p>
            <p className="help">
              If the shortcut is missing, follow the{" "}
              <a
                href="https://github.com/pingdotgg/t3code/blob/v0.1.11/README.md#install"
                target="_blank"
                rel="noreferrer"
              >
                Windows installation guide
              </a>
              .
            </p>
          </div>
        </li>
        <li>
          <span className="step-number" aria-hidden="true">
            2
          </span>
          <div className="step-body">
            <h3>Sign in to T3</h3>
            <p>
              Open the sign-in link shown by the shortcut. If you installed the CLI manually, run{" "}
              <code>t3 up --connect --no-lan --yes --headless</code> in Windows PowerShell to get the sign-in
              link.
            </p>
            <p>
              In the Windows desktop app, enable T3 Connect under{" "}
              <strong>Settings → Sharing &amp; access</strong> and leave the app open.
            </p>
          </div>
        </li>
        <li>
          <span className="step-number" aria-hidden="true">
            3
          </span>
          <OpenT3Environment>
            {" "}
            Keep the Windows account signed in to stay connected. After a reboot, sign in to Windows again.
          </OpenT3Environment>
        </li>
      </ol>
    </div>
  );
}
