import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/")({
  beforeLoad: ({ location }) => {
    const hash = location.hash;
    const path =
      hash === "monitoring"
        ? "/machines"
        : hash.startsWith("approvals")
          ? "/settings/approvals"
          : hash.startsWith("alert-")
            ? "/machines"
            : "/workspaces";
    throw redirect({ href: `${path}${location.searchStr}${hash ? `#${hash}` : ""}`, replace: true });
  },
});
