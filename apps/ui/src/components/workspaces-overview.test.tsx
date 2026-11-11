import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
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

it("opens one create form at a time under the machine that owns it", async () => {
  const fetcher = vi.fn(async (url: string) => ({
    ok: true,
    json: async () =>
      url === "/owner/nodes"
        ? [
            { node: "one", name: "Carrot", state: "Ready" },
            { node: "two", name: "Pea", state: "Ready" },
          ]
        : { workspaces: [], templates: {} },
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspacesOverview />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "New workspace on Pea" }));
  expect(document.getElementById("create-two")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "New workspace on Carrot" }));
  expect(document.getElementById("create-two")).toBeNull();
  expect(document.getElementById("create-one")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(document.getElementById("create-one")).toBeNull();
});

it("opens the hub's create form for an old GitHub callback", async () => {
  const before = location.pathname + location.search + location.hash;
  history.replaceState(null, "", "/workspaces?github_callback=1&state=public-state&code=public-code");
  const fetcher = vi.fn(async () => ({
    ok: true,
    json: async () => [
      { node: "hub", name: "Basil", state: "Ready", role: "hub" },
      { node: "leaf", name: "Aubergine", state: "Ready" },
    ],
  }));
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspacesOverview />
      </QueryClientProvider>,
    );
    await vi.waitFor(() => expect(document.getElementById("create-hub")).not.toBeNull());
    expect(document.getElementById("create-leaf")).toBeNull();
  } finally {
    history.replaceState(null, "", before);
    vi.unstubAllGlobals();
  }
});
