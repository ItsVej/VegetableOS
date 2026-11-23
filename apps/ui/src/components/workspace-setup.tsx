import { DesktopConnectionGuide } from "./desktop-connection-guide";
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
  const { windows } = useWorkspace(node, name);
  const machine = useMachineNames()(node);
  if (!windows) return null;
  return (
    <section className="panel" aria-labelledby="windows-setup-title">
      <div className="panel-head">
        <h2 id="windows-setup-title">Set up Windows 11</h2>
        <p>Open the graphical Incus console to finish Windows setup and sign in.</p>
      </div>
      {windows.state === "Stopped" && <p className="notice">Click Start above to power on the workspace.</p>}
      <h3>Open the Windows desktop</h3>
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
      <h3>Finish first-run setup</h3>
      <p>
        Follow the Windows prompts if they appear. Sign in with your Windows account and activate your copy
        using your own licence.
      </p>
    </section>
  );
}

function UbuntuSetup({ node, name }: { node: string; name: string }) {
  const { workspace } = useWorkspace(node, name);
  if (!workspace) return null;
  const stopped = workspace.state === "Stopped";
  const mcpProblem =
    workspace.mcp_delivery === "error" || workspace.mcp_delivery === "template-refresh-required";
  return (
    <>
      <section className="panel" aria-labelledby="t3-code-title">
        <div className="panel-head">
          <h2 id="t3-code-title">Open this workspace in T3 Code</h2>
          <p>Models run through the hub, using the accounts you connected in Models.</p>
        </div>
        {stopped && (
          <p className="notice" role="status">
            <strong>This workspace is stopped.</strong> Start it first; the steps below work once it is
            running.
          </p>
        )}
        <DesktopConnectionGuide
          workspaceName={workspace.name}
          node={node}
          enabled={Boolean(workspace.t3_connect)}
        />
      </section>
      <section className="panel" aria-labelledby="agent-title">
        <div className="panel-head">
          <h2 id="agent-title">Agent</h2>
          <p>What an agent in this workspace can already use.</p>
        </div>
        <dl className="facts facts-rows">
          <div>
            <dt>Built-in MCP server</dt>
            <dd role={mcpProblem ? "alert" : undefined}>{mcpDeliveryText(workspace.mcp_delivery)}</dd>
          </div>
          <div>
            <dt>Models</dt>
            <dd>Through the hub, with the accounts connected in Models.</dd>
          </div>
        </dl>
      </section>
    </>
  );
}
