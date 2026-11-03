import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { Gauge, Monitoring } from "./-metrics";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("exposes labelled gauges and text history", () => {
  render(
    <Gauge name="pool_data_percent" points={[{ observed_at: 1, metrics: { pool_data_percent: 80 } }]} />,
  );
  expect(screen.getByRole("meter", { name: "Pool data (%)" })).toHaveValue(80);
  expect(screen.getByRole("img")).toHaveAccessibleName(/1 samples/);
});
it("shows unavailable instead of a fabricated zero", () => {
  render(<Gauge name="cpu_percent" points={[]} />);
  expect(screen.getByText(/unavailable/)).toBeVisible();
});
it("shows the no-telemetry state", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Monitoring />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("No node telemetry received yet.")).toBeVisible();
});
it("announces actual rounded extrema and uses a fixed percentage scale", () => {
  const { container } = render(
    <Gauge
      name="memory_psi"
      points={[
        { observed_at: 1, metrics: { memory_psi: 0.123456 } },
        { observed_at: 2, metrics: { memory_psi: 0.4 } },
      ]}
    />,
  );
  expect(screen.getByRole("img")).toHaveAccessibleName(/minimum 0.12, maximum 0.4/);
  expect(container.querySelector("polyline")?.getAttribute("points")).toBe("0,39.95308672 200,39.848");
  const meter = screen.getByRole("meter");
  expect(meter).toHaveAttribute("low", "0");
  expect(meter).toHaveAttribute("high", "10");
  expect(meter).toHaveAttribute("optimum", "0");
});
it("shows an error without a contradictory empty state", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockImplementation(async (_url: string) => {
      if (_url.endsWith("/owner/metrics"))
        return { ok: true, json: async () => [{ node: "node", last_seen: 1 }] };
      throw new Error("offline");
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Monitoring />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Measurements unavailable/)).toBeVisible();
  expect(screen.queryByText("No measurements in the last seven days.")).not.toBeInTheDocument();
});

it("renders the push destination for each persisted alert", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockImplementation(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/metrics"
          ? [{ node: "node", last_seen: 1 }]
          : {
              points: [],
              workspaces: [],
              alerts: [{ id: 42, rule: "pool", workspace: "", observed_at: 1 }],
            },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Monitoring />
    </QueryClientProvider>,
  );
  expect((await screen.findByText(/^Disk .* full/)).id).toBe("alert-42");
});

it("scrolls to a notification alert after delayed measurements load", async () => {
  history.replaceState(null, "", "/#alert-42");
  const scroll = vi.fn();
  const original = HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.scrollIntoView = scroll;
  let resolve!: (value: unknown) => void;
  const measurements = new Promise((done) => {
    resolve = done;
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: () =>
        url === "/owner/metrics" ? Promise.resolve([{ node: "node", last_seen: 1 }]) : measurements,
    })),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Monitoring />
      </QueryClientProvider>,
    );
    await screen.findByText("Loading measurements…");
    expect(scroll).not.toHaveBeenCalled();
    await act(async () =>
      resolve({
        points: [],
        workspaces: [],
        alerts: [{ id: 42, rule: "pool", workspace: "", observed_at: 1 }],
      }),
    );
    const alert = await screen.findByText(/^Disk .* full/);
    await waitFor(() => expect(scroll).toHaveBeenCalled());
    expect(scroll.mock.instances[0]).toBe(alert);
  } finally {
    HTMLElement.prototype.scrollIntoView = original;
    history.replaceState(null, "", "/");
  }
});

it.each([5, 20, 20.01, 100])("marks battery attention only at or below 20 percent (%s)", (percent) => {
  const { container } = render(
    <Gauge name="battery_percent" points={[{ observed_at: 1, metrics: { battery_percent: percent } }]} />,
  );
  expect(container.querySelector(".metric-card")?.classList.contains("attention")).toBe(percent <= 20);
});
