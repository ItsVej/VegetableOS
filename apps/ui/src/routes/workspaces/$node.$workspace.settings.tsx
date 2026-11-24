import { createFileRoute } from "@tanstack/react-router";
import { WindowsWorkspaceSettings, WorkspaceSettingsTab } from "@/components/workspace-settings";
export const Route = createFileRoute("/workspaces/$node/$workspace/settings")({
  component: () => {
    const { node, workspace } = Route.useParams();
    const { kind } = Route.useSearch();
    if (kind === "windows") return <WindowsWorkspaceSettings node={node} name={workspace} />;
    return <WorkspaceSettingsTab node={node} workspace={workspace} />;
  },
});
