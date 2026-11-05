import { createFileRoute, Outlet } from "@tanstack/react-router";
import { WorkspacePage } from "@/components/workspace-page";
export const Route = createFileRoute("/workspaces/$node/$workspace")({ component: WorkspaceLayout });
function WorkspaceLayout() {
  const { node, workspace } = Route.useParams();
  return (
    <WorkspacePage node={node} workspace={workspace}>
      <Outlet />
    </WorkspacePage>
  );
}
