import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/")({
  beforeLoad: ({ location }) => {
    const hash = location.hash;
    const path =
      hash === "monitoring"
        ? "/settings/activity"
        : hash.startsWith("approvals")
          ? "/settings/approvals"
          : hash.startsWith("alert-")
            ? "/settings/machines"
            : hash === "start-work" || /github_(callback|installed)/.test(location.searchStr)
              ? "/settings"
              : "/workspaces";
    throw redirect({ href: `${path}${location.searchStr}${hash ? `#${hash}` : ""}`, replace: true });
  },
});
