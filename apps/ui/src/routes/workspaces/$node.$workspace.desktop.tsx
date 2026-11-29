import { createFileRoute } from "@tanstack/react-router";
import { WorkspaceDesktopTab } from "@/components/workspace-desktop";

export const Route = createFileRoute("/workspaces/$node/$workspace/desktop")({
  component: () => {
    const { node, workspace } = Route.useParams();
    const { kind } = Route.useSearch();
    return <WorkspaceDesktopTab node={node} workspace={workspace} kind={kind} />;
  },
});
