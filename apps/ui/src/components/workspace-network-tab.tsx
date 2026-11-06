import { WorkspaceNetwork } from "./workspace-network";

export function WorkspaceNetworkTab({ node, workspace }: { node: string; workspace: string }) {
  return (
    <section className="panel" aria-labelledby="network-title">
      <div className="panel-head">
        <h2 id="network-title">Network access</h2>
      </div>
      <WorkspaceNetwork node={node} workspace={workspace} />
    </section>
  );
}
