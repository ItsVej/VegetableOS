import { createFileRoute } from "@tanstack/react-router";
import { WorkspaceAgentContextTab } from "@/components/workspace-agent-context";
export const Route = createFileRoute("/workspaces/$node/$workspace/agent-context")({
  component: () => {
    const { node, workspace } = Route.useParams();
    const { kind } = Route.useSearch();
    return <WorkspaceAgentContextTab node={node} workspace={workspace} kind={kind} />;
  },
});
