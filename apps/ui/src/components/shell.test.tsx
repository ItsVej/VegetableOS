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
  for (const path of ["/", "/approvals", "/machines", "/assistant", "/settings"]) {
    mount(path, false);
    expect(await screen.findByRole("heading", { name: "Sign in with your passkey" })).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("navigation")).toBeNull();
    cleanup();
  }
  expect(fetcher.mock.calls.every(([url]) => url === "/auth/status")).toBe(true);
});
it("deep links, marks navigation current, and supports Back without chat fetching approvals", async () => {
  const fetcher = vi.fn().mockResolvedValue({ ok: true, json: async () => [] });
  vi.stubGlobal("fetch", fetcher);
  const router = mount("/assistant");
  expect(await screen.findByRole("heading", { name: "Assistant" })).toBeVisible();
  expect(fetcher.mock.calls.some(([url]) => url.includes("approvals"))).toBe(false);
  fireEvent.click(within(screen.getByRole("navigation", { name: "Main" })).getByText("Settings"));
  expect(await screen.findByRole("heading", { name: "Settings" })).toBeVisible();
  expect(within(screen.getByRole("navigation", { name: "Main" })).getByText("Settings")).toHaveAttribute(
    "aria-current",
    "page",
  );
  router.history.back();
  expect(await screen.findByRole("heading", { name: "Assistant" })).toBeVisible();
});
it("orders Needs you as approvals, monitoring alerts, then paused tasks", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => {
        if (url === "/owner/metrics") return [{ node: "one", last_seen: Date.now() / 1000 }];
        if (url === "/owner/approvals") return [{}];
        if (url.endsWith("/metrics"))
          return {
            points: [],
            workspaces: [],
            active_alerts: [{ id: 1, rule: "pool", workspace: "work", metrics: {} }],
          };
        if (url.endsWith("/paused-tasks")) return ["task-one"];
        return [];
      },
    })),
  );
  mount("/settings/activity");
  await screen.findByText("task-one is paused");
  const needs = screen.getByRole("region", { name: "Needs you" });
  await waitFor(() => expect(within(needs).getAllByRole("link")).toHaveLength(3));
  expect(
    within(needs)
      .getAllByRole("link")
      .map((a) => a.textContent),
  ).toEqual([
    expect.stringContaining("your passkey"),
    expect.stringContaining("disk"),
    expect.stringContaining("task-one is paused"),
  ]);
});
it("retains the public credential identifier on Settings remount", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  localStorage.setItem("veg-public-credential-id", "AQ");
  for (let i = 0; i < 2; i++) {
    mount("/settings");
    await screen.findByRole("heading", { name: "Settings" });
    fireEvent.click(screen.getByText("Advanced · Recovery and passkeys"));
    expect(screen.getByLabelText(/Pinned public credential ID/)).toHaveValue("AQ");
    cleanup();
  }
  localStorage.clear();
});

it("keeps emergency controls reachable during a hub outage", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 503 }));
  mount("/settings");
  expect(await screen.findByText(/Can’t reach your garden/)).toBeVisible();
  expect(screen.getByRole("navigation", { name: "Main" })).toBeVisible();
  expect(screen.getAllByRole("button", { name: "Frost everything" }).length).toBeGreaterThan(0);
});
it("offers root-console registration without a session", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 403 }));
  mount("/", false);
  const fallback = await screen.findByText("Set up without a code");
  expect(fallback.closest("details")).not.toHaveAttribute("open");
  fireEvent.click(fallback);
  expect(screen.getByRole("button", { name: "Register passkey" })).toBeVisible();
  fireEvent.change(screen.getByLabelText("Public credential ID (the hub must still verify Step 4)"), {
    target: { value: "AQID" },
  });
  expect(localStorage.getItem("veg-public-credential-id")).toBe("AQID");
  localStorage.removeItem("veg-public-credential-id");
});

it("uses the real setup-code flow on protected deep links before any dashboard request", async () => {
  const fetcher = vi.fn(async (url: string) => ({
    ok: true,
    json: async () => (url === "/auth/status" ? { owner: false, signed_in: false } : { attempts_left: 3 }),
  }));
  vi.stubGlobal("fetch", fetcher);
  for (const path of ["/", "/approvals", "/machines", "/assistant", "/settings"]) {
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
  await screen.findByRole("heading", { name: "Settings" });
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

it("keeps three mobile labels on one line at narrow widths", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync("src/index.css", "utf8");
  expect(css).toContain("grid-template-columns: repeat(3, minmax(0, 1fr))");
  const mobile = css.slice(css.lastIndexOf("@media (max-width: 640px)"));
  expect(mobile).toContain("white-space: nowrap");
  expect(mobile).toContain("overflow-wrap: normal");
  expect(mobile).toContain("font-size: 12px");
  expect(mobile).toMatch(/\.nav-full-label\s*\{\s*display: none/);
  expect(mobile).toMatch(/\.nav-short-label\s*\{\s*display: inline/);
});

it("hands off focus to main-content on ordinary route change and browser back", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/assistant");
  await screen.findByRole("heading", { name: "Assistant" });

  const main = document.getElementById("main-content");
  expect(main).not.toBeNull();

  // Navigate to settings via Main nav
  fireEvent.click(within(screen.getByRole("navigation", { name: "Main" })).getByText("Settings"));
  await screen.findByRole("heading", { name: "Settings" });
  expect(document.activeElement).toBe(main);

  // Navigate Back
  router.history.back();
  await screen.findByRole("heading", { name: "Assistant" });
  expect(document.activeElement).toBe(main);
});

it("shows only Models, Workspaces and Settings and preserves old approval deep links", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const router = mount("/approvals#approvals-" + "01".repeat(32));
  await screen.findByRole("heading", { name: "Approvals" });
  expect(router.state.location.pathname).toBe("/settings/approvals");
  expect(router.state.location.hash).toBe("approvals-" + "01".repeat(32));
  expect(
    within(screen.getByRole("navigation", { name: "Main" }))
      .getAllByRole("link")
      .map((a) => a.textContent),
  ).toEqual(["Models", "WorkspacesWorkspaces", "Settings"]);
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
  await waitFor(() => expect(router.state.location.pathname).toBe("/settings/activity"));
  expect(router.state.location.hash).toBe("monitoring");
});
it("opens recovery and records from Settings hash links", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  mount("/settings");
  await screen.findByRole("heading", { name: "Settings" });
  for (const hash of ["#records", "#advanced-recovery"]) {
    const details = document.getElementById("advanced-recovery") as HTMLDetailsElement;
    details.open = false;
    window.location.hash = hash;
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    expect(details.open).toBe(true);
  }
  window.location.hash = "";
});

it("preserves opaque GitHub callback bytes through the old root redirect", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const search = "?github_callback=1&code=12345678901234567890&state=1e400";
  const router = mount(`/${search}`);
  await screen.findByRole("heading", { name: "Settings" });
  expect(router.state.location.pathname).toBe("/settings");
  expect(router.state.location.searchStr).toBe(search);
});
