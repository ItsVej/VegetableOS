import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/settings/")({
  beforeLoad: ({ location }) => {
    const path = ["instructions", "skills"].includes(location.hash)
      ? "/settings/agent-defaults"
      : ["owner", "advanced-recovery"].includes(location.hash)
        ? "/settings/safety"
        : location.hash === "updates"
          ? "/settings/machines"
          : "/settings/approvals";
    throw redirect({ href: path + (location.hash === "updates" ? "#updates" : ""), replace: true });
  },
});
