import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/approvals/")({
  beforeLoad: ({ location }) => {
    throw redirect({
      href: `/settings/approvals${location.searchStr}${location.hash ? `#${location.hash}` : ""}`,
      replace: true,
    });
  },
});
