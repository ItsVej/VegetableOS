import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext } from "@tanstack/react-router";

import { AppShell } from "@/components/shell";

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: AppShell,
  notFoundComponent: () => (
    <main>
      <header className="page-head">
        <div>
          <h1>Nothing at this address</h1>
          <p className="subtitle">The page may have moved, or the link is incomplete.</p>
        </div>
      </header>
      <a className="button-primary" href="/workspaces">
        Back to Workspaces
      </a>
    </main>
  ),
});
