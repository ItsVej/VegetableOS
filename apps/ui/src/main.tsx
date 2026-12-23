import { QueryClientProvider } from "@tanstack/react-query";
import { createRouter, RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createQueryClient } from "./lib/query-client";
import { routerSearch } from "./lib/router-search";
import { routeTree } from "./routeTree.gen";
import "./index.css";

const queryClient = createQueryClient();
const router = createRouter({
  ...routerSearch,
  routeTree,
  context: { queryClient },
  // Pages cross-fade where the browser supports view transitions; reduced motion turns it off in CSS.
  defaultViewTransition: true,
  // Going back returns to where the owner was on the list, not to its top.
  scrollRestoration: true,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");

createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </StrictMode>,
);

if ("serviceWorker" in navigator && import.meta.env.PROD) {
  // This policy can bless only the fixed, same-origin worker, never arbitrary code.
  const factory = (
    window as Window & {
      trustedTypes?: {
        createPolicy: (
          name: string,
          rules: { createScriptURL: (url: string) => string },
        ) => { createScriptURL: (url: string) => string };
      };
    }
  ).trustedTypes;
  const worker = factory
    ? factory
        .createPolicy("veg-worker", {
          createScriptURL: (url) => {
            if (url !== "/sw.js") throw new Error("Unexpected service worker URL");
            return url;
          },
        })
        .createScriptURL("/sw.js")
    : "/sw.js";
  navigator.serviceWorker.register(worker).catch(() => {
    /* The live UI still works without an offline shell. */
  });
}
