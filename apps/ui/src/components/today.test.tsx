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
vi.mock("./records", () => ({ ActivityList: () => null }));
vi.mock("./updates", () => ({ UpdateNotice: () => null }));
vi.mock("./vegetables", () => ({ useMachineNames: () => () => "Carrot", approvalTitle: () => "Review" }));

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
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/metrics"
          ? [{ node: "node", last_seen: 1700000000 }]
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
  expect(screen.queryByText("Carrot stopped reporting")).not.toBeInTheDocument();
});
