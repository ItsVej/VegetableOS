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
  fireEvent.click(screen.getByText("Technical details"));
  expect(screen.getByText(/Machine: node-two/)).toBeVisible();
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
  await screen.findByText("CPU (%): unavailable");
  if (laptop) {
    const meter = await screen.findByRole("meter", { name: "Battery (%)" });
    expect(meter).toHaveValue(17);
    expect(meter).toHaveAttribute("low", "20");
    expect(meter).toHaveAttribute("high", "25");
    expect(meter).toHaveAttribute("optimum", "100");
    expect(meter.closest(".metric-card")).toHaveClass("attention");
  } else expect(screen.queryByRole("meter", { name: "Battery (%)" })).not.toBeInTheDocument();
});

it("lists stopped and incomplete workspaces and starts an existing workspace", async () => {
  const fetch = vi.fn(async (url: string) => ({
    ok: true,
    json: async () =>
      url.endsWith("/start-work")
        ? {
            workspaces: [
              {
                name: "test",
                delete_blocked_reason: null,
                state: "Stopped",
                size: "64GiB",
                cpus: "4",
                memory: "8GiB",
                template: "ubuntu-test",
                created_at: "2026-11-03T10:00:00Z",
              },
              {
                name: "partial",
                state: "Stopped",
                delete_blocked_reason:
                  "Incomplete workspace: clean up on the machine with sudo veg-node workspace delete partial",
              },
            ],
            templates: { coding: { workspace: "test" }, other: { workspace: "elsewhere" } },
          }
        : {},
  }));
  vi.stubGlobal("fetch", fetch);
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "test" })).toBeVisible();
  expect(screen.getByRole("heading", { name: "partial" })).toBeVisible();
  for (const summary of screen.getAllByText("More workspace options")) fireEvent.click(summary);
  for (const value of ["64GiB", "4", "8GiB", "ubuntu-test"]) expect(screen.getByText(value)).toBeVisible();
  expect(document.querySelector("time")).toHaveAttribute("datetime", "2026-11-03T10:00:00Z");
  expect(screen.queryByRole("button", { name: "Start other" })).not.toBeInTheDocument();
  fireEvent.click(screen.getAllByText("Set up T3 Code")[0]!);
  expect(screen.getByText("veg workspace ssh-config test --write")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Start workspace test" }));
  expect(await screen.findByText("Workspace test started.")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/start",
    expect.objectContaining({ method: "POST" }),
  );
  expect(screen.queryByRole("button", { name: /snapshot|stop/i })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Delete test" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Delete partial" })).not.toBeInTheDocument();
  expect(screen.getByText(/Incomplete workspace: clean up/)).toBeVisible();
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

it("starts and stops a workspace and refreshes its state", async () => {
  let state = "Stopped";
  const fetch = vi.fn(async (url: string) => {
    if (url.endsWith("/start")) state = "Running";
    if (url.endsWith("/stop")) state = "Stopped";
    return { ok: true, json: async () => ({ workspaces: [{ name: "demo", state }], templates: {} }) };
  });
  vi.stubGlobal("fetch", fetch);
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="one" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Start workspace demo" }));
  expect(await screen.findByText("Workspace demo started.")).toBeVisible();
  fireEvent.click(await screen.findByRole("button", { name: "Stop workspace demo" }));
  expect(await screen.findByText("Workspace demo stopped.")).toBeVisible();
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

it.each([
  [409, "This machine is busy with another workspace operation. Try again shortly."],
  [404, "Workspace not found. Refresh the workspace list."],
  [409, "This workspace is already running."],
])("shows closed workspace errors (%s)", async (status, message) => {
  let complete: (() => void) | undefined;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url.endsWith("/start")) {
        await new Promise<void>((resolve) => {
          complete = resolve;
        });
        return { ok: false, status, text: async () => message };
      }
      return {
        ok: true,
        json: async () => ({ workspaces: [{ name: "demo", state: "Stopped" }], templates: {} }),
      };
    }),
  );
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="one" />
    </QueryClientProvider>,
  );
  const start = await screen.findByRole("button", { name: "Start workspace demo" });
  fireEvent.click(start);
  expect(start).toBeDisabled();
  expect(start).toHaveTextContent("Starting…");
  complete?.();
  expect(await screen.findByRole("alert")).toHaveTextContent(message);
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
  await screen.findByText("CPU (%): unavailable");
  if (laptop) {
    const meter = await screen.findByRole("meter", { name: "Battery (%)" });
    expect(meter).toHaveValue(17);
    expect(meter).toHaveAttribute("low", "20");
    expect(meter).toHaveAttribute("high", "25");
    expect(meter).toHaveAttribute("optimum", "100");
    expect(meter.closest(".metric-card")).toHaveClass("attention");
  } else expect(screen.queryByRole("meter", { name: "Battery (%)" })).not.toBeInTheDocument();
});

it("lists stopped and incomplete workspaces and starts an existing workspace", async () => {
  const fetch = vi.fn(async (url: string) => ({
    ok: true,
    json: async () =>
      url.endsWith("/start-work")
        ? {
            workspaces: [
              {
                name: "test",
                delete_blocked_reason: null,
                state: "Stopped",
                size: "64GiB",
                cpus: "4",
                memory: "8GiB",
                template: "ubuntu-test",
                created_at: "2026-11-03T10:00:00Z",
              },
              {
                name: "partial",
                state: "Stopped",
                delete_blocked_reason:
                  "Incomplete workspace: clean up on the machine with sudo veg-node workspace delete partial",
              },
            ],
            templates: { coding: { workspace: "test" }, other: { workspace: "elsewhere" } },
          }
        : {},
  }));
  vi.stubGlobal("fetch", fetch);
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "test" })).toBeVisible();
  expect(screen.getByRole("heading", { name: "partial" })).toBeVisible();
  for (const summary of screen.getAllByText("More workspace options")) fireEvent.click(summary);
  for (const value of ["64GiB", "4", "8GiB", "ubuntu-test"]) expect(screen.getByText(value)).toBeVisible();
  expect(document.querySelector("time")).toHaveAttribute("datetime", "2026-11-03T10:00:00Z");
  expect(screen.queryByRole("button", { name: "Start other" })).not.toBeInTheDocument();
  fireEvent.click(screen.getAllByText("Set up T3 Code")[0]!);
  expect(screen.getByText("veg workspace ssh-config test --write")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Start workspace test" }));
  expect(await screen.findByText("Workspace test started.")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/start",
    expect.objectContaining({ method: "POST" }),
  );
  expect(screen.queryByRole("button", { name: /snapshot|stop/i })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Delete test" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Delete partial" })).not.toBeInTheDocument();
  expect(screen.getByText(/Incomplete workspace: clean up/)).toBeVisible();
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

it.each([true, false])("requests a passkey operation for T3 Connect (%s)", async (enabled) => {
  const fetch = vi.fn(async () => ({
    ok: true,
    json: async () => ({
      workspaces: [{ name: "demo", state: "Running", t3_connect: enabled }],
      templates: {},
    }),
  }));
  vi.stubGlobal("fetch", fetch);
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByText("More workspace options"));
  const connectButton = await screen.findByRole("button", {
    name: enabled ? "Disable T3 Connect" : "Enable T3 Connect",
  });
  expect(screen.getByText(/Use a dedicated T3 account/)).toBeVisible();
  fireEvent.click(connectButton);
  expect(await screen.findByText(/Review T3 Connect in Approvals/)).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/t3-connect",
    expect.objectContaining({
      method: "POST",
      body: JSON.stringify({ workspace: "demo", enabled: !enabled }),
    }),
  );
  expect(screen.getByText(/Any process in this workspace/)).toBeVisible();
  expect(screen.getByText(/The T3 hosts are not bound/)).toBeVisible();
  if (enabled) {
    fireEvent.click(screen.getByText("T3 Connect setup"));
    expect(screen.getByText("t3 connect login --headless")).toBeVisible();
    expect(screen.getByText("t3 up --connect")).toBeVisible();
  } else {
    expect(screen.queryByText("T3 Connect setup")).not.toBeInTheDocument();
    expect(screen.queryByText("t3 connect login --headless")).not.toBeInTheDocument();
  }
});
