import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { WorkspacesOverview } from "./workspaces-overview";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("keeps reachable machines visible and links to workspace setup", async () => {
  const fetcher = vi.fn(async (url: string) => {
    if (url.includes("broken")) throw new Error("offline");
    return {
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [
              { node: "one", name: "Carrot", state: "Ready" },
              { node: "broken", name: "Pea", state: "Offline" },
            ]
          : {
              workspaces: [
                {
                  name: "demo",
                  delete_blocked_reason: null,
                  state: "Stopped",
                  size: "64GiB",
                  cpus: "4",
                  memory: "8GiB",
                  template: "ubuntu",
                  created_at: "2026-01-01T00:00:00Z",
                  t3_connect: false,
                  mcp_delivery: "template-refresh-required",
                },
              ],
              templates: {},
            },
    };
  });
  vi.stubGlobal("fetch", fetcher);
  const { container } = render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspacesOverview />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "demo" })).toBeVisible();
  expect(await screen.findByText(/listing unavailable/)).toHaveAttribute("role", "alert");
  expect(screen.queryByRole("heading", { name: "Workspace access" })).not.toBeInTheDocument();
  expect(fetcher.mock.calls.every(([url]) => !url.endsWith("/workspace-access"))).toBe(true);
  expect(container.querySelector("table")).toBeNull();
  expect(screen.getByText(/64GiB/)).toBeVisible();
  expect(screen.getByRole("link", { name: "demo" })).toHaveAttribute("href", "/workspaces/one/demo/setup");
  expect(screen.getByText("Stopped")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Delete demo" })).toBeNull();
});
