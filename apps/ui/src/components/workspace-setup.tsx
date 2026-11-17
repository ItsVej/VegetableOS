import { DesktopConnectionGuide } from "./desktop-connection-guide";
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

export function WorkspaceSetupTab({ node, workspace: name }: { node: string; workspace: string }) {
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
