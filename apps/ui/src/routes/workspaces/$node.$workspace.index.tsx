import { createFileRoute, redirect } from "@tanstack/react-router";
// The workspace URL opens Set up; older links keep working.
export const Route = createFileRoute("/workspaces/$node/$workspace/")({
  beforeLoad: ({ params, search }) => {
    throw redirect({ to: "/workspaces/$node/$workspace/setup", params, search, replace: true });
  },
});
