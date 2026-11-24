import { NetworkAddresses, WorkspaceNetwork } from "./workspace-network";
import { useWorkspace } from "./workspace-page";

export function WorkspaceNetworkTab({
  node,
  workspace,
  kind,
}: {
  node: string;
  workspace: string;
  kind: "windows" | undefined;
}) {
  const { windows } = useWorkspace(node, workspace);
  const offline = windows?.network_attached === false;
  const windowsAddress = offline ? "Not assigned" : "Unavailable";
  return (
    <section className="panel" aria-labelledby="network-title">
      <div className="panel-head">
        <h2 id="network-title">Network</h2>
      </div>
      {kind === "windows" && !windows?.network_attached ? (
        <>
          <NetworkAddresses internal={windowsAddress} publicAddress={windowsAddress} />
          {offline && (
            <>
              <p>No network adapter attached.</p>
              <p>
                Canopy assigns a private address when this workspace starts. If it is already running, stop it
                and start it again.
              </p>
            </>
          )}
        </>
      ) : (
        <WorkspaceNetwork
          node={node}
          workspace={workspace}
          unattended={windows?.unattended === true}
          {...(kind ? { kind } : {})}
        />
      )}
    </section>
  );
}
