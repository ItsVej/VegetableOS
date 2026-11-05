import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/machines/")({
  beforeLoad: ({ location }) => {
    throw redirect({
      href: `/settings/machines${location.searchStr}${location.hash ? `#${location.hash}` : ""}`,
      replace: true,
    });
  },
});
