import { createFileRoute } from "@tanstack/react-router";
import { Workspaces } from "@/components/nodes";
export const Route = createFileRoute("/workspaces/$node/$workspace")({ component: WorkspacePage });
function WorkspacePage() {
  const { node, workspace } = Route.useParams();
  return (
    <main>
      <a href="/workspaces">All workspaces</a>
      <Workspaces node={node} selected={workspace} headingLevel={2} />
    </main>
  );
}
