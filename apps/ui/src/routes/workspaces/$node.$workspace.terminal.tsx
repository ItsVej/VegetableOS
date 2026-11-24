import { createFileRoute } from "@tanstack/react-router";
import { WorkspaceTerminalTab } from "@/components/workspace-terminal";
export const Route = createFileRoute("/workspaces/$node/$workspace/terminal")({
  component: () => {
    const { node, workspace } = Route.useParams();
    const { kind } = Route.useSearch();
    return <WorkspaceTerminalTab node={node} workspace={workspace} kind={kind} />;
  },
});
