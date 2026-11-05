import { createFileRoute } from "@tanstack/react-router";
import { WorkspaceSettingsTab } from "@/components/workspace-settings";
export const Route = createFileRoute("/workspaces/$node/$workspace/settings")({
  component: () => {
    const { node, workspace } = Route.useParams();
    return <WorkspaceSettingsTab node={node} workspace={workspace} />;
  },
});
