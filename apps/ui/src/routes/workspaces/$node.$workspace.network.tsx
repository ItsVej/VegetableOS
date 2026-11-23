import { createFileRoute } from "@tanstack/react-router";
import { WorkspaceNetworkTab } from "@/components/workspace-network-tab";
export const Route = createFileRoute("/workspaces/$node/$workspace/network")({
  component: () => {
    const { node, workspace } = Route.useParams();
    const { kind } = Route.useSearch();
    return <WorkspaceNetworkTab node={node} workspace={workspace} kind={kind} />;
  },
});
