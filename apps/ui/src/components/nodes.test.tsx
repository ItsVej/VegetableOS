import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Nodes } from "./nodes";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("shows each machine's display name, identity and offline state", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => [
        { node: "node-one", name: "Carrot", state: "Ready" },
        { node: "node-two", name: "Broccoli", state: "Offline" },
      ],
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Nodes />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "Carrot" })).toBeVisible();
  expect(screen.getByRole("heading", { name: "Broccoli" })).toBeVisible();
  expect(screen.getByText("Offline")).toBeVisible();
  const opener = screen.getAllByRole("button", { name: "View machine →" })[1]!;
  opener.focus();
  fireEvent.click(opener);
  expect(screen.getByRole("complementary", { name: "Machine details" })).toHaveFocus();
  expect(screen.getAllByRole("heading", { name: "Workspaces" })).toHaveLength(1);
  expect(screen.getByRole("heading", { name: "Recovery" })).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Close machine details" }));
  expect(opener).toHaveFocus();
});

it.each([true, false])("shows battery percentage only on a laptop (%s)", async (laptop) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "node-one", name: "Carrot", state: "Ready" }]
          : url.endsWith("/metrics") && url !== "/owner/metrics"
            ? { points: [{ observed_at: 1, metrics: laptop ? { battery_percent: 17 } : {} }], workspaces: [] }
            : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Nodes />
    </QueryClientProvider>,
  );
  await screen.findByRole("heading", { name: "Carrot" });
  await screen.findByText("CPU: unavailable");
  if (laptop) {
    const meter = await screen.findByRole("meter", { name: "Battery (%)" });
    expect(meter).toHaveValue(17);
    expect(meter).toHaveAttribute("low", "20");
    expect(meter).toHaveAttribute("high", "25");
    expect(meter).toHaveAttribute("optimum", "100");
    expect(meter.closest(".metric-card")).toHaveClass("attention");
  } else expect(screen.queryByRole("meter", { name: "Battery (%)" })).not.toBeInTheDocument();
});

it("lists workspaces as cards that open the workspace page, including incomplete ones", async () => {
  const fetch = vi.fn(async (url: string) => ({
    ok: true,
    json: async () =>
      url.endsWith("/start-work")
        ? {
            workspaces: [
              { name: "test", delete_blocked_reason: null, state: "Running", size: "64GiB" },
              {
                name: "partial",
                state: "Stopped",
                delete_blocked_reason:
                  "Incomplete workspace: clean up on the machine with sudo veg-node workspace delete partial",
              },
            ],
            templates: {},
          }
        : {},
  }));
  vi.stubGlobal("fetch", fetch);
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" machine="Carrot" />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "test" })).toBeVisible();
  expect(screen.getByRole("link", { name: "test" })).toHaveAttribute(
    "href",
    "/workspaces/node-one/test/setup",
  );
  expect(screen.getByRole("link", { name: "partial" })).toHaveAttribute(
    "href",
    "/workspaces/node-one/partial/setup",
  );
  expect(screen.getByText("Running")).toBeVisible();
  expect(screen.getByText("64 GiB disk")).toBeVisible();
  expect(screen.getByText("Incomplete")).toBeVisible();
  // A stopped card starts inline; delete stays on the workspace page.
  expect(screen.getByRole("button", { name: "Start workspace partial" })).toBeVisible();
});

it("shows an opted-in Windows pilot under its machine with its Incus console instructions", async () => {
  const fetch = vi.fn(async (url: string) => ({
    ok: true,
    json: async () =>
      url.endsWith("/start-work")
        ? { workspaces: [], windows_pilots: [{ name: "win11-pilot", state: "Stopped" }] }
        : [],
  }));
  vi.stubGlobal("fetch", fetch);
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="aubergine" machine="Aubergine" />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "win11-pilot" })).toBeVisible();
  expect(screen.getByText("Windows pilot")).toBeVisible();
  expect(screen.getByText("Stopped")).toBeVisible();
  expect(screen.queryByText("No workspaces on this machine yet.")).not.toBeInTheDocument();
  expect(screen.queryByRole("link", { name: "win11-pilot" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Start workspace win11-pilot" }));
  await screen.findByText("Workspace win11-pilot started.");
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/aubergine/workspaces/win11-pilot/start?kind=windows",
    expect.objectContaining({ method: "POST" }),
  );
  fireEvent.click(screen.getByText("Incus console"));
  expect(screen.getByText("sudo incus console win11-pilot --type=vga")).toBeInTheDocument();
});

it("shows listing unavailable when Incus cannot list workspaces", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ workspaces: null, workspace_listing: "unavailable", templates: {} }),
    }),
  );
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Workspace listing unavailable/)).toHaveAttribute("role", "alert");
  expect(screen.queryByText("No workspaces on this machine yet.")).not.toBeInTheDocument();
});

it("counts stopped workspaces from the listing even when telemetry is empty", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "one", name: "Carrot", state: "Ready" }]
          : url.endsWith("/start-work")
            ? { workspaces: [{ name: "demo", state: "Stopped" }] }
            : url.endsWith("/metrics") && url !== "/owner/metrics"
              ? { points: [], workspaces: [] }
              : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Nodes fleetView />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("1 workspace")).toBeVisible();
  expect(await screen.findByText(/1 workspace ·/)).toBeVisible();
});

it("names an interrupted whole-machine reservation on the machine card", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "node-one", name: "Carrot", state: "Ready" }]
          : url.endsWith("/start-work")
            ? { whole_machine: "partial", workspaces: [] }
            : url.endsWith("/metrics") && url !== "/owner/metrics"
              ? { points: [], workspaces: [] }
              : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Nodes />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Workspace partial takes the whole machine")).toBeVisible();
});

it("shows paused work on the card before opening machine recovery", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "one", name: "Basil", state: "Ready" }]
          : url.endsWith("/paused-tasks")
            ? ["work"]
            : url.endsWith("/start-work")
              ? { workspaces: [] }
              : url.endsWith("/metrics") && url !== "/owner/metrics"
                ? { points: [] }
                : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Nodes fleetView />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("1 paused")).toBeVisible();
  expect(screen.queryByRole("complementary", { name: "Machine details" })).toBeNull();
});
