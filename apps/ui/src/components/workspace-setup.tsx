import { useState } from "react";
import { request } from "@/lib/api";
import { DesktopConnectionGuide, WindowsConnectionGuide } from "./desktop-connection-guide";
import { NotifySuggestion } from "./notifications";
import { useMachineNames } from "./vegetables";
import { useWorkspace } from "./workspace-page";

export function mcpDeliveryText(delivery: string | undefined) {
  switch (delivery) {
    case "ready":
      return "Registered";
    case "template-refresh-required":
      return "Replace the system disk in Settings: veg-guest is missing or unusable.";
    case "error":
      return "Registration failed. Check CLI configuration syntax and paths, then start again. Existing settings were preserved.";
    default:
      return "Not checked. Start this workspace to register the MCP.";
  }
}

export function WorkspaceSetupTab({
  node,
  workspace: name,
  kind,
}: {
  node: string;
  workspace: string;
  kind: "windows" | undefined;
}) {
  if (kind === "windows") return <WindowsSetup node={node} name={name} />;
  return <UbuntuSetup node={node} name={name} />;
}

function WindowsSetup({ node, name }: { node: string; name: string }) {
  const { windows, starting, stopping, listing } = useWorkspace(node, name);
  const machine = useMachineNames()(node);
  if (!windows) return null;
  const stopped = windows.state === "Stopped";
  return (
    <>
      <section className="panel" aria-labelledby="t3-code-title">
        <div className="panel-head">
          <h2 id="t3-code-title">Open this workspace in T3 Code</h2>
          <p>Use T3 Connect to open the Windows workspace from your computer or phone.</p>
        </div>
        {listing.data?.frozen !== true && (
          <NotRunning starting={starting} stopping={stopping} stopped={stopped} />
        )}
        <WindowsConnectionGuide node={node} workspaceName={name} />
      </section>
      <section className="panel" aria-labelledby="windows-desktop">
        <div className="panel-head">
          <h2 id="windows-desktop">Windows desktop</h2>
          <p>Use the Desktop tab here, or a SPICE viewer on your own network.</p>
        </div>
        <p>From a graphical session on {machine} with a SPICE viewer, run this command.</p>
        <pre>
          <code>{`sudo incus console ${name} --type=vga`}</code>
        </pre>
        <p>
          From a trusted Incus client, replace <code>REMOTE</code> with the configured remote for {machine}.
        </p>
        <pre>
          <code>{`incus console REMOTE:${name} --type=vga`}</code>
        </pre>
        {windows.unattended ? (
          <WindowsInitialPassword key={`${node}/${name}`} node={node} name={name} />
        ) : (
          <>
            <h3>Finish first-run setup</h3>
            <p>
              Follow the Windows prompts if they appear. Sign in with your Windows account and activate
              Windows using your own licence.
            </p>
          </>
        )}
        {windows.context_supported && <WindowsWorkspaceAccess node={node} name={name} />}
      </section>
    </>
  );
}

function WindowsWorkspaceAccess({ node, name }: { node: string; name: string }) {
  const alias = `veg-windows-${node}-${name}`;
  return (
    <details className="disclosure">
      <summary>Connect over SSH</summary>
      <p>
        Windows sets up OpenSSH with the machine owner’s SSH keys at first sign-in. To refresh the keys, open
        administrator PowerShell in the VEGINSTR drive.
      </p>
      <pre>
        <code>{String.raw`powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\enable-ssh.ps1`}</code>
      </pre>
      <p>
        In Windows, read <code>C:\ProgramData\ssh\ssh_host_ed25519_key.pub</code>. Copy the public key into
        your computer’s <code>~/.ssh/known_hosts</code>, with <code>{alias}</code> as the hostname.
      </p>
      <p>
        Replace <code>NODE_SSH_ALIAS</code> with your SSH connection to this node. The node account needs
        passwordless sudo for the proxy command. Use your Windows username if it differs from <code>veg</code>
        .
      </p>
      <pre>
        <code>{`ssh -t -o 'ProxyCommand=ssh -T NODE_SSH_ALIAS sudo -n /usr/bin/veg-node windows-ssh ${name}' -o StrictHostKeyChecking=yes -o HostKeyAlias=${alias} veg@${alias} powershell.exe`}</code>
      </pre>
    </details>
  );
}

function WindowsInitialPassword({ node, name }: { node: string; name: string }) {
  const [password, setPassword] = useState<string>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState(false);

  async function reveal() {
    setLoading(true);
    setError(false);
    try {
      const result = (await request(
        "GET",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/windows-initial-password`,
      )) as { username?: string; password?: string };
      if (result.username !== "veg" || typeof result.password !== "string") throw new Error();
      setPassword(result.password);
    } catch {
      setError(true);
    } finally {
      setLoading(false);
    }
  }

  return (
    <>
      <h3>Windows sign-in</h3>
      <p>
        Windows sets up networking and signs in as <code>veg</code> on first boot. If the license terms appear
        on an existing workspace, review them in the console. Use the generated password for later sign-ins.
      </p>
      {password ? (
        <>
          <p>
            Initial password <code>{password}</code>
          </p>
          <button type="button" onClick={() => setPassword(undefined)}>
            Hide password
          </button>
        </>
      ) : (
        <button type="button" disabled={loading} onClick={() => void reveal()}>
          Show initial password
        </button>
      )}
      {error && <p role="alert">Initial password unavailable. Start the workspace and try again.</p>}
      <p>Activate Windows using your own licence.</p>
    </>
  );
}

function UbuntuSetup({ node, name }: { node: string; name: string }) {
  const { workspace, starting, stopping, listing } = useWorkspace(node, name);
  if (!workspace) return null;
  const stopped = workspace.state === "Stopped";
  const frozen = listing.data?.frozen === true;
  const mcpProblem =
    workspace.mcp_delivery === "error" || workspace.mcp_delivery === "template-refresh-required";
  return (
    <>
      <section className="panel" aria-labelledby="t3-code-title">
        <div className="panel-head">
          <h2 id="t3-code-title">Open this workspace in T3 Code</h2>
          <p>Models run through the hub, using the accounts you connect in Models.</p>
        </div>
        {!frozen && <NotRunning starting={starting} stopping={stopping} stopped={stopped} />}
        {frozen ? (
          // Nothing in a frosted workspace answers: the banner above holds the one thing to do.
          <p className="muted">The steps to open it come back when its machine is thawed.</p>
        ) : (
          <DesktopConnectionGuide
            workspaceName={workspace.name}
            node={node}
            enabled={Boolean(workspace.t3_connect)}
          />
        )}
      </section>
      {/* Said only when it is not simply working. */}
      {workspace.mcp_delivery !== "ready" && !starting && (
        <section className="panel" aria-labelledby="agent-title">
          <div className="panel-head">
            <h2 id="agent-title">Agent tools</h2>
          </div>
          <p role={mcpProblem ? "alert" : undefined}>{mcpDeliveryText(workspace.mcp_delivery)}</p>
        </section>
      )}
      {!stopped && !starting && !frozen && <NotifySuggestion />}
    </>
  );
}

/** Why the steps cannot be followed right now, in one line. A running workspace needs none. */
function NotRunning({
  starting,
  stopping,
  stopped,
}: {
  starting: boolean;
  stopping: boolean;
  stopped: boolean;
}) {
  if (!starting && !stopping && !stopped) return null;
  return (
    <p className="notice" role="status">
      <strong>This workspace is {starting ? "starting" : stopping ? "stopping" : "stopped"}.</strong>{" "}
      {starting
        ? "This can take a few minutes, and goes on if you leave this page. The steps below work once it is running."
        : stopping
          ? "This can take a few minutes, and goes on if you leave this page."
          : "Start it first; the steps below work once it is running."}
    </p>
  );
}
