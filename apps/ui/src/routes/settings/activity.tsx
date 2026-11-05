import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/settings/activity")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/machines", replace: true });
  },
});
