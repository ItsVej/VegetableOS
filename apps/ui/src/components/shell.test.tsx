import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRouter, RouterProvider } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { routerSearch } from "@/lib/router-search";
import { routeTree } from "@/routeTree.gen";

function mount(path = "/", authenticated = true) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  if (authenticated) queryClient.setQueryData(["auth-status"], { owner: true, signed_in: true });
  const router = createRouter({
    ...routerSearch,
    routeTree,
    history: createMemoryHistory({ initialEntries: [path] }),
    context: { queryClient },
  });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("shows only sign in on every protected deep link without exposing 403 alerts", async () => {
  const fetcher = vi.fn().mockResolvedValue({ ok: false, status: 403 });
  vi.stubGlobal("fetch", fetcher);
  for (const path of ["/", "/approvals", "/machines", "/models", "/settings"]) {
    mount(path, false);
    expect(await screen.findByRole("heading", { name: "Sign in to Canopy" })).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("navigation")).toBeNull();
    cleanup();
  }
  expect(fetcher.mock.calls.every(([url]) => url === "/auth/status")).toBe(true);
});
it("deep links, marks navigation current, and supports Back without chat fetching approvals", async () => {
  const fetcher = vi.fn().mockResolvedValue({ ok: true, json: async () => [] });
  vi.stubGlobal("fetch", fetcher);
  const router = mount("/models");
  expect(await screen.findByRole("heading", { name: "Models" })).toBeVisible();
  expect(fetcher.mock.calls.some(([url]) => url.includes("approvals"))).toBe(false);
  fireEvent.click(within(screen.getByRole("navigation", { name: "Main" })).getByText("Settings"));
  expect(await screen.findByRole("heading", { name: "Approvals" })).toBeVisible();
  expect(within(screen.getByRole("navigation", { name: "Main" })).getByText("Settings")).toHaveAttribute(
    "aria-current",
    "page",
  );
  router.history.back();
  expect(await screen.findByRole("heading", { name: "Models" })).toBeVisible();
});

it("keeps emergency controls reachable during a hub outage", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 503 }));
  mount("/settings");
  expect(await screen.findByText(/Can’t reach your garden/)).toBeVisible();
  expect(screen.getByRole("navigation", { name: "Main" })).toBeVisible();
  expect(screen.getAllByRole("button", { name: /^Frost everything/ }).length).toBeGreaterThan(0);
});
it("offers a signed-out owner the passkey and the way back from a lost one, not first-time setup", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 403 }));
  mount("/", false);
  expect(await screen.findByRole("button", { name: "Sign in with your passkey" })).toBeVisible();
  // First-time setup belongs to a hub without an owner. Here it read as "nothing can be recovered".
  expect(screen.queryByText("Set up without a code")).toBeNull();
  expect(screen.queryByRole("button", { name: "Register passkey" })).toBeNull();
  fireEvent.click(screen.getByText("Lost your passkey?"));
  expect(screen.getByText(/Your machines and workspaces stay as they are\./)).toBeVisible();
  expect(screen.getByText("veg owner recover")).toBeVisible();
});

it("uses the real setup-code flow on protected deep links before any dashboard request", async () => {
  const fetcher = vi.fn(async (url: string) => ({
    ok: true,
    json: async () => (url === "/auth/status" ? { owner: false, signed_in: false } : { attempts_left: 3 }),
  }));
  vi.stubGlobal("fetch", fetcher);
  for (const path of ["/", "/approvals", "/machines", "/models", "/settings"]) {
    mount(path, false);
    expect(await screen.findByRole("heading", { name: "Welcome to your garden" })).toBeVisible();
    expect(await screen.findByText("3 attempts left")).toBeVisible();
    expect(screen.getByLabelText("Setup code").closest(".auth-card")).not.toBeNull();
    expect(screen.queryByRole("navigation")).toBeNull();
    cleanup();
  }
  expect(fetcher.mock.calls.every(([url]) => ["/auth/status", "/auth/bootstrap"].includes(url))).toBe(true);
});
it("keeps the redesigned shell mounted and inert while renewing a session", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/settings");
  await screen.findByRole("heading", { name: "Approvals" });
  const home = screen.getByTestId("home");
  const navigation = screen.getByRole("navigation", { name: "Main" });
  const client = router.options.context!.queryClient;
  act(() => client.setQueryData(["auth-status"], { owner: true, signed_in: false }));
  expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeVisible();
  expect(home).toHaveAttribute("inert");
  expect(navigation).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Sign in with your passkey" })).toHaveFocus();
  act(() => client.setQueryData(["auth-status"], { owner: true, signed_in: true }));
  expect(screen.getByRole("navigation", { name: "Main" })).toBe(navigation);
  await waitFor(() => expect(home).not.toHaveAttribute("inert"));
});

it("keeps four mobile labels on one line at narrow widths", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync("src/index.css", "utf8");
  expect(css).toContain("grid-template-columns: repeat(4, minmax(0, 1fr))");
  // The rule that styles the bar's links, wherever it sits in the file. e2e/layout.e2e.ts
  // measures the result in a real browser.
  const link = /\.bottom-bar a \{([^}]*)\}/.exec(css)?.[1] ?? "";
  expect(link).toContain("white-space: nowrap");
  expect(link).toContain("overflow-wrap: normal");
  expect(link).toContain("font-size: 12px");
});

it("hands off focus to main-content on ordinary route change and browser back", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/models");
  await screen.findByRole("heading", { name: "Models" });

  const main = document.getElementById("main-content");
  expect(main).not.toBeNull();

  // Navigate to settings via Main nav
  fireEvent.click(within(screen.getByRole("navigation", { name: "Main" })).getByText("Settings"));
  await screen.findByRole("heading", { name: "Approvals" });
  expect(main?.contains(document.activeElement)).toBe(true);

  // Navigate Back
  router.history.back();
  await screen.findByRole("heading", { name: "Models" });
  expect(main?.contains(document.activeElement)).toBe(true);
});

it("shows Workspaces, Machines, Models and Settings and preserves old approval deep links", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/approvals#approvals-" + "01".repeat(32));
  await screen.findByRole("heading", { name: "Approvals" });
  expect(router.state.location.pathname).toBe("/settings/approvals");
  expect(router.state.location.hash).toBe("approvals-" + "01".repeat(32));
  expect(
    within(screen.getByRole("navigation", { name: "Main" }))
      .getAllByRole("link")
      .map((a) => a.textContent),
  ).toEqual(["Workspaces", "Machines", "Models", "Settings"]);
});
it("opens a single workspace with T3 Code first and reports missing workspaces", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url.endsWith("/start-work")
          ? {
              workspaces: [
                { name: "demo", state: "Stopped" },
                { name: "other", state: "Running" },
              ],
            }
          : [],
    })),
  );
  const router = mount("/workspaces/one/demo");
  await screen.findByRole("heading", { name: "Open this workspace in T3 Code", level: 2 });
  await waitFor(() => expect(router.state.location.pathname).toBe("/workspaces/one/demo/setup"));
  expect(screen.getAllByRole("heading", { name: "demo", level: 1 })).toHaveLength(1);
  expect(screen.queryByRole("heading", { name: "other" })).toBeNull();
  expect(screen.getByRole("button", { name: "Start workspace demo" })).toBeVisible();
  expect(screen.getByRole("link", { name: "Set up" })).toHaveAttribute("aria-current", "page");
  await router.navigate({
    to: "/workspaces/$node/$workspace",
    params: { node: "one", workspace: "missing" },
  });
  expect(await screen.findByText(/Workspace not found/)).toBeVisible();
  await router.navigate({
    to: "/workspaces/$node/$workspace",
    params: { node: "one", workspace: "demo\u202e" },
  });
  expect(screen.queryByText("demo\u202e")).toBeNull();
  expect(screen.getByRole("heading", { name: "Workspace", level: 1 })).toBeVisible();
});

it("keeps the monitoring notification pointed at activity", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/#monitoring");
  await waitFor(() => expect(router.state.location.pathname).toBe("/machines"));
  expect(router.state.location.hash).toBe("monitoring");
});

it("keeps the old Machines address working, with what it pointed at", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/settings/machines#machine-one");
  await waitFor(() => expect(router.state.location.pathname).toBe("/machines"));
  expect(router.state.location.hash).toBe("machine-one");
  expect(await screen.findByRole("heading", { name: "Machines", level: 1 })).toBeVisible();
  // Machines is a place of its own: no Settings tabs above it.
  expect(screen.queryByRole("navigation", { name: "Settings sections" })).toBeNull();
});
