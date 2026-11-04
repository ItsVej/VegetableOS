import { alertBody, alertTitle } from "./today";

it.each([
  [
    "snapshots_stale",
    "Carrot has missed routine snapshots",
    /two hours.*running operations.*snapshot service/,
  ],
  ["on_battery", "Carrot is running on battery (20%)", /Check the charger.*own power adapter/],
  ["battery_low", "Carrot’s battery is low (20%)", /switch off.*battery runs out.*own charger/],
  ["node_offline", "Carrot stopped reporting", /Last seen.*power and network/s],
  ["memory_pressure", "Carrot is short on memory", /Memory pressure.*running tasks/],
  ["pool", "Carrot’s workspace disk is 87% full", /storage.*metadata.*snapshot/],
  [
    "spend_near_ceiling",
    "Carrot’s model spend is near this month’s limit",
    /Model spend.*this month.*budget/,
  ],
  ["stuck_vm", "Task in ws-build on Carrot may be stuck", /task in workspace ‘ws-build’.*five minutes/],
])("explains %s with specific title and action", (rule, title, body) => {
  expect(
    alertTitle(
      "Carrot",
      rule,
      { pool_data_percent: 82, pool_metadata_percent: 87, battery_percent: 20 },
      "ws-build",
    ),
  ).toBe(title);
  expect(alertBody(rule, "ws-build", 1700000000)).toMatch(body);
});

it("shows the last reporting time and handles unavailable measurements", () => {
  expect(alertBody("node_offline", "", 1700000000)).toContain(new Date(1700000000 * 1000).toLocaleString());
  expect(alertBody("node_offline")).toContain("Last seen time is unavailable");
  expect(alertTitle("Carrot", "pool", {})).toContain("nearly full");
});

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: React.ReactNode }) => <a href="/machines">{children}</a>,
}));
vi.mock("./nodes", () => ({ Nodes: () => null }));
vi.mock("./records", () => ({ ActivityList: () => null, relativeTime: () => "5 minutes ago" }));
vi.mock("./updates", () => ({ UpdateNotice: () => null }));
vi.mock("./vegetables", () => ({
  useMachineNames: () => (node: string) =>
    node === "node-beet" ? "Beet" : node === "node-turnip" ? "Turnip" : "Carrot",
  approvalTitle: () => "Review",
}));

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { Today } from "./today";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("renders and counts only active alerts, using the outage's original last-seen time", async () => {
  const started = 1700000000;
  const recoveries = [
    "on_battery_recovered",
    "battery_low_recovered",
    "node_recovered",
    "pool_recovered",
    "memory_pressure_recovered",
    "spend_near_ceiling_recovered",
    "stuck_vm_recovered",
  ].map((rule, id) => ({ id, rule, workspace: "" }));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/metrics"
          ? [{ node: "node", last_seen: 1800000000 }]
          : url === "/owner/nodes/node/metrics"
            ? {
                alerts: [...recoveries, { id: 20, rule: "pool", workspace: "" }],
                points: [{ metrics: { pool_data_percent: 99 } }],
                active_alerts: [
                  ...recoveries,
                  {
                    id: 21,
                    rule: "node_offline",
                    workspace: "",
                    observed_at: started + 180,
                    last_seen: started,
                    metrics: {},
                  },
                  {
                    id: 22,
                    rule: "pool",
                    workspace: "",
                    observed_at: started,
                    metrics: { pool_data_percent: 87 },
                  },
                ],
              }
            : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("2 things need you.")).toBeVisible();
  expect(screen.getByText("Carrot stopped reporting")).toBeVisible();
  expect(screen.getByText("Carrot’s workspace disk is 87% full")).toBeVisible();
  expect(screen.getByText(/Last seen/)).toHaveTextContent(new Date(started * 1000).toLocaleString());
  expect(screen.queryByText("Carrot needs attention")).not.toBeInTheDocument();
  expect(screen.queryByText(/99%/)).not.toBeInTheDocument();
});

it("shows a clear status when only recovered history remains", async () => {
  const fresh = Math.floor(Date.now() / 1000);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/metrics"
          ? [{ node: "node", last_seen: fresh }]
          : url === "/owner/nodes"
            ? [{ node: "node", name: "Carrot", state: "Ready" }]
            : url === "/owner/nodes/node/metrics"
              ? {
                  active_alerts: [],
                  alerts: [
                    { id: 1, rule: "node_offline" },
                    { id: 2, rule: "node_recovered" },
                    { id: 3, rule: "pool_recovered" },
                  ],
                }
              : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("No items to show.")).toBeVisible();
  expect(screen.getByText("Everything's growing.")).toBeVisible();
  expect(screen.getByText("1 machine healthy")).toBeVisible();
  expect(screen.queryByText("Carrot stopped reporting")).not.toBeInTheDocument();
});

it("marks health partial when active_alerts is missing from node metrics", async () => {
  const fresh = Math.floor(Date.now() / 1000);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/metrics"
          ? [{ node: "node", last_seen: fresh }]
          : url === "/owner/nodes"
            ? [{ node: "node", name: "Carrot", state: "Ready" }]
            : url === "/owner/nodes/node/metrics"
              ? { alerts: [{ id: 1, rule: "node_recovered" }] } // missing active_alerts
              : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Garden health partially unavailable.")).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).toBeNull();
  expect(screen.getByText("1 machine ready / recent")).toBeVisible();
});

it("marks health partial when telemetry last_seen is stale", async () => {
  const stale = Math.floor(Date.now() / 1000) - 300;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/metrics"
          ? [{ node: "node", last_seen: stale }]
          : url === "/owner/nodes"
            ? [{ node: "node", name: "Carrot", state: "Ready" }]
            : url === "/owner/nodes/node/metrics"
              ? { active_alerts: [] }
              : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Garden health partially unavailable.")).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).toBeNull();
});

it("shows explicit task query failure when tasks endpoint errors", async () => {
  const fresh = Math.floor(Date.now() / 1000);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/tasks") return { ok: false, status: 500, json: async () => ({}) };
      return {
        ok: true,
        json: async () =>
          url === "/owner/metrics"
            ? [{ node: "node", last_seen: fresh }]
            : url === "/owner/nodes"
              ? [{ node: "node", name: "Carrot", state: "Ready" }]
              : url === "/owner/nodes/node/metrics"
                ? { active_alerts: [] }
                : [],
      };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Unable to load task counts from the hub.")).toBeVisible();
  expect(screen.getByText(/task count unavailable/)).toBeVisible();
});

it("shows unavailable state when metrics query fails and does not claim everything is growing", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/metrics") return { ok: false, status: 500, json: async () => ({}) };
      return { ok: true, json: async () => [] };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Garden health unavailable.")).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent("Unable to load monitoring data");
  expect(screen.queryByText("Everything's growing.")).not.toBeInTheDocument();
});

it("shows partially unavailable state when a node metrics query fails", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/metrics")
        return { ok: true, json: async () => [{ node: "node-1", last_seen: 1700000000 }] };
      if (url === "/owner/nodes/node-1/metrics") return { ok: false, status: 500, json: async () => ({}) };
      return { ok: true, json: async () => [] };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Garden health partially unavailable.")).toBeVisible();
  expect(
    screen.getByText("Some machine telemetry could not be loaded. Showing available data."),
  ).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).not.toBeInTheDocument();
});

it("shows non-ready machine in Needs you and does not claim everything is growing when ready + offline nodes exist with empty alerts", async () => {
  const fresh = Math.floor(Date.now() / 1000);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => {
        if (url === "/owner/metrics") {
          return [
            { node: "node", last_seen: fresh },
            { node: "node-beet", last_seen: fresh },
          ];
        }
        if (url === "/owner/nodes") {
          return [
            { node: "node", name: "Carrot", state: "Ready" },
            { node: "node-beet", name: "Beet", state: "Offline" },
          ];
        }
        if (url.includes("/metrics")) {
          return { active_alerts: [] };
        }
        return [];
      },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("1 thing needs you.")).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).not.toBeInTheDocument();
  expect(screen.getByText("Beet is offline")).toBeVisible();
  expect(screen.getByText("Check power and network connection for Beet.")).toBeVisible();
  expect(screen.getByRole("link", { name: /Open Beet/ })).toBeVisible();
  expect(screen.getByText(/1 unavailable/)).toBeVisible();
});

it("handles all non-ready machines without claiming healthy count or that everything is growing", async () => {
  const fresh = Math.floor(Date.now() / 1000);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => {
        if (url === "/owner/metrics") {
          return [
            { node: "node-beet", last_seen: fresh },
            { node: "node-turnip", last_seen: fresh },
          ];
        }
        if (url === "/owner/nodes") {
          return [
            { node: "node-beet", name: "Beet", state: "Offline" },
            { node: "node-turnip", name: "Turnip", state: "Joining" },
          ];
        }
        if (url.includes("/metrics")) {
          return { active_alerts: [] };
        }
        return [];
      },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("1 thing needs you.")).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).not.toBeInTheDocument();
  expect(screen.queryByText(/machine healthy/)).not.toBeInTheDocument();
  expect(screen.getByText("Beet is offline")).toBeVisible();
  expect(screen.getByText(/1 joining/)).toBeVisible();
  expect(screen.getByText(/1 unavailable/)).toBeVisible();
});

it("marks health partial and shows missing telemetry when directory is empty for known fleet", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => {
        if (url === "/owner/metrics") {
          return []; // empty directory
        }
        if (url === "/owner/nodes") {
          return [{ node: "node", name: "Carrot", state: "Ready" }];
        }
        return [];
      },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Garden health partially unavailable.")).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).not.toBeInTheDocument();
  expect(screen.getByText("Carrot: missing telemetry")).toBeVisible();
});

it("shows per-machine freshness when a node has a stale sample despite fresh HTTP response", async () => {
  const stale = Math.floor(Date.now() / 1000) - 300;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => {
        if (url === "/owner/metrics") {
          return [{ node: "node", last_seen: stale }];
        }
        if (url === "/owner/nodes") {
          return [{ node: "node", name: "Carrot", state: "Ready" }];
        }
        if (url.includes("/metrics")) {
          return { active_alerts: [] };
        }
        return [];
      },
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Today />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Garden health partially unavailable.")).toBeVisible();
  expect(screen.queryByText("Everything's growing.")).not.toBeInTheDocument();
  expect(screen.getByText("Carrot: telemetry last seen 5 minutes ago")).toBeVisible();
});
