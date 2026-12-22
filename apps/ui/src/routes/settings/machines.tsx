import { createFileRoute, redirect } from "@tanstack/react-router";
// Machines moved out of Settings. Old links, bookmarks and notifications still land.
export const Route = createFileRoute("/settings/machines")({
  beforeLoad: ({ location }) => {
    throw redirect({
      href: `/machines${location.searchStr}${location.hash ? `#${location.hash}` : ""}`,
      replace: true,
    });
  },
});
