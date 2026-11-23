import { createFileRoute } from "@tanstack/react-router";
import { WorkspaceSetupTab } from "@/components/workspace-setup";
export const Route = createFileRoute("/workspaces/$node/$workspace/setup")({
  component: () => {
    const { node, workspace } = Route.useParams();
    const { kind } = Route.useSearch();
    return <WorkspaceSetupTab node={node} workspace={workspace} kind={kind} />;
  },
});
