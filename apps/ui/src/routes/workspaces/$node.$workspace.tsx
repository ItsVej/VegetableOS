import { createFileRoute, Outlet } from "@tanstack/react-router";
import { WorkspacePage } from "@/components/workspace-page";
export const Route = createFileRoute("/workspaces/$node/$workspace")({
  validateSearch: (search: Record<string, unknown>): { kind?: "windows" } =>
    search.kind === "windows" ? { kind: "windows" } : {},
  component: WorkspaceLayout,
});
function WorkspaceLayout() {
  const { node, workspace } = Route.useParams();
  const { kind } = Route.useSearch();
  return (
    <WorkspacePage
      key={`${node}/${workspace}/${kind ?? "ubuntu"}`}
      node={node}
      workspace={workspace}
      kind={kind}
    >
      <Outlet />
    </WorkspacePage>
  );
}
