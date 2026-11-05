import { createFileRoute, redirect } from "@tanstack/react-router";
export const Route = createFileRoute("/assistant/")({
  beforeLoad: ({ location }) => {
    throw redirect({
      href: `/settings/assistant${location.searchStr}${location.hash ? `#${location.hash}` : ""}`,
      replace: true,
    });
  },
});
