import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/")({
  beforeLoad: ({ location }) => {
    const hash = location.hash;
    if (/github_(callback|installed)/.test(location.searchStr)) {
      let path = "/workspaces";
      try {
        const saved = sessionStorage.getItem("veg-github-return");
        if (
          !/github_installed/.test(location.searchStr) &&
          saved &&
          /^\/workspaces\/[a-zA-Z0-9_-]+\/[a-zA-Z0-9_-]+\/settings$/.test(saved)
        )
          path = saved;
      } catch {}
      throw redirect({ href: `${path}${location.searchStr}`, replace: true });
    }
    const path =
      hash === "monitoring"
        ? "/settings/machines"
        : hash.startsWith("approvals")
          ? "/settings/approvals"
          : hash.startsWith("alert-")
            ? "/settings/machines"
            : "/workspaces";
    throw redirect({ href: `${path}${location.searchStr}${hash ? `#${hash}` : ""}`, replace: true });
  },
});
