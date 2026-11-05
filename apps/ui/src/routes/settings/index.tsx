import { createFileRoute, redirect } from "@tanstack/react-router";
import { Home } from "@/components/home";
export const Route = createFileRoute("/settings/")({
  beforeLoad: ({ location }) => {
    if (location.hash === "models-title") throw redirect({ to: "/models", replace: true });
  },
  component: () => <Home area="settings" />,
});
