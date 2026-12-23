import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/settings/activity")({
  beforeLoad: () => {
    throw redirect({ to: "/machines", replace: true });
  },
});
