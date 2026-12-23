import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRouter, RouterProvider } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { routerSearch } from "@/lib/router-search";
import { routeTree } from "@/routeTree.gen";

function mount(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  queryClient.setQueryData(["auth-status"], { owner: true, signed_in: true });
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
const workspace = {
  name: "test",
  delete_blocked_reason: null,
  state: "Stopped",
  size: "64GiB",
  cpus: "4",
  memory: "8GiB",
  template: "ubuntu-test",
  created_at: "2026-11-03T10:00:00Z",
  mcp_delivery: "ready",
};
function stub(
  options: {
    state?: string;
    hub?: boolean;
    onStart?: () => Promise<Response>;
    networkedWindows?: boolean;
    unattendedWindows?: boolean;
    windowsContext?: boolean;
  } = {},
) {
  let state = options.state ?? "Stopped";
  const fetch = vi.fn(async (url: string, _options?: RequestInit) => {
    if (/\/start(?:\?|$)/.test(url)) {
      if (options.onStart) return options.onStart();
      state = "Running";
    }
    if (/\/stop(?:\?|$)/.test(url)) state = "Stopped";
    if (url.endsWith("/windows-initial-password"))
      return { ok: true, json: async () => ({ username: "veg", password: "test-only-password" }) };
    if (url === "/owner/nodes")
      return {
        ok: true,
        json: async () => [
          { node: "node-one", name: "Carrot", state: "Ready", role: options.hub ? "hub" : "" },
        ],
      };
    if (/\/network(?:\?|$)/.test(url))
      return {
        ok: true,
        json: async () => ({
          internal_ipv4: "10.231.20.30",
          policy: { other_workspaces: false, local_network: true, internet: false },
        }),
      };
    if (url.endsWith("/start-work"))
      return {
        ok: true,
        json: async () => ({
          workspaces: [
            { ...workspace, state },
            {
              name: "partial",
              state: "Stopped",
              delete_blocked_reason: "Incomplete workspace: clean up on the machine",
            },
          ],
          windows_pilots: [
            {
              name: "test",
              state,
              network_attached: options.networkedWindows ?? false,
              unattended: options.unattendedWindows,
              context_supported: options.windowsContext,
              delete_supported: true,
            },
          ],
          templates: {},
        }),
      };
    return { ok: true, json: async () => ({}) };
  });
  vi.stubGlobal("fetch", fetch);
  return fetch;
}
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("opens Set up with the name, status, machine, summary rail and tab links", async () => {
  stub();
  const router = mount("/workspaces/node-one/test/");
  expect(await screen.findByRole("heading", { name: "test", level: 1 })).toBeVisible();
  expect(router.state.location.pathname).toBe("/workspaces/node-one/test/setup");
  expect((await screen.findAllByText("Stopped"))[0]).toBeVisible();
  expect(screen.getAllByText("Carrot")[0]).toBeVisible();
  const tabs = within(screen.getByRole("navigation", { name: "Workspace sections" })).getAllByRole("link");
  expect(tabs.map((a) => a.textContent)).toEqual([
    "Set up",
    "Terminal",
    "Desktop",
    "Instructions",
    "Network",
    "Settings",
  ]);
  expect(tabs[0]).toHaveAttribute("aria-current", "page");
  expect(tabs[1]).toHaveAttribute("href", "/workspaces/node-one/test/terminal");
  expect(tabs[2]).toHaveAttribute("href", "/workspaces/node-one/test/desktop");
  expect(tabs[5]).toHaveAttribute("href", "/workspaces/node-one/test/settings");
  expect(screen.getByRole("button", { name: "Allow T3 Connect" })).toBeVisible();
  expect(screen.getByText("veg workspace ssh-config test --write")).not.toBeVisible();
  fireEvent.click(screen.getByText("Connect over SSH instead"));
  expect(screen.getByText("veg workspace ssh-config test --write")).toBeVisible();
  expect(screen.getByText("veg-workspace-test")).toBeVisible();
  const rail = screen.getByRole("complementary", { name: "Workspace summary" });
  for (const value of ["64 GiB", "4", "8 GiB"]) expect(within(rail).getByText(value)).toBeVisible();
  expect(await within(rail).findByText("Local network: allowed")).toBeVisible();
  expect(within(rail).getByText("Internet: off")).toBeVisible();
  // Agent tools that are simply working are not announced.
  expect(screen.queryByText("Registered")).toBeNull();
  expect(screen.getByText(/This workspace is stopped/)).toBeVisible();
  expect(screen.getAllByRole("button", { name: "Start workspace test" })).toHaveLength(1);
  expect(screen.queryByText(/curl -fsSL/)).toBeNull();
});

it("starts from the header, then stops from the actions menu, refreshing the state", async () => {
  const fetch = stub();
  mount("/workspaces/node-one/test/setup");
  fireEvent.click(await screen.findByRole("button", { name: "Start workspace test" }));
  expect(await screen.findByText("Workspace test started.")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/start",
    expect.objectContaining({ method: "POST" }),
  );
  // On Set up the steps carry the T3 Code action, so the header shows only the actions menu.
  await waitFor(() => expect(screen.queryByRole("button", { name: /Start workspace test/ })).toBeNull());
  expect(screen.queryByRole("link", { name: "Connect T3 Code" })).toBeNull();
  const more = screen.getByRole("button", { name: "More actions" });
  fireEvent.click(more);
  const menu = screen.getByRole("menu", { name: "More actions" });
  expect(within(menu).getByRole("menuitem", { name: "Stop workspace test" })).toHaveFocus();
  fireEvent.keyDown(menu, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(more).toHaveFocus();
  fireEvent.click(more);
  fireEvent.click(screen.getByRole("menuitem", { name: "Stop workspace test" }));
  expect(await screen.findByText("Workspace test stopped.")).toBeVisible();
  expect(await screen.findByRole("button", { name: "Start workspace test" })).toBeVisible();
});

it("turns a Windows workspace off only after the owner has confirmed it", async () => {
  const fetch = stub({ state: "Running" });
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  mount("/workspaces/node-one/test/setup?kind=windows");
  const turnOff = async () => {
    fireEvent.click(await screen.findByRole("button", { name: "More actions" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Turn off now…" }));
  };
  const path = "/owner/nodes/node-one/workspaces/test/stop?kind=windows&force=true";
  await turnOff();
  expect(confirm).toHaveBeenCalledWith(expect.stringContaining("Turn off test now?"));
  expect(fetch.mock.calls.some(([url]) => url === path)).toBe(false);
  confirm.mockReturnValue(true);
  await turnOff();
  expect(await screen.findByText("Workspace test stopped.")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(path, expect.objectContaining({ method: "POST" }));
  confirm.mockRestore();
});

it.each([
  [409, "This machine is busy with another workspace operation. Try again shortly."],
  [404, "Workspace not found. Refresh the workspace list."],
])("shows closed workspace errors (%s)", async (status, message) => {
  let complete: (() => void) | undefined;
  stub({
    onStart: async () => {
      await new Promise<void>((resolve) => {
        complete = resolve;
      });
      return { ok: false, status, text: async () => message } as unknown as Response;
    },
  });
  mount("/workspaces/node-one/test/setup");
  const start = await screen.findByRole("button", { name: "Start workspace test" });
  fireEvent.click(start);
  expect(start).toBeDisabled();
  expect(start).toHaveTextContent("Starting…");
  expect(screen.getAllByText("Starting…").length).toBeGreaterThan(1);
  complete?.();
  expect(await screen.findByRole("alert")).toHaveTextContent(message);
});

it("keeps resources, Git access, recovery, usage and the exact-name delete in Settings", async () => {
  stub({ hub: true });
  const router = mount("/workspaces/node-one/test/settings");
  expect(await screen.findByRole("heading", { name: "Resources", level: 2 })).toBeVisible();
  for (const value of ["64 GiB", "4", "8 GiB", "ubuntu-test"]) expect(screen.getByText(value)).toBeVisible();
  expect(document.querySelector("time")).toHaveAttribute("datetime", "2026-11-03T10:00:00Z");
  expect(screen.getByRole("link", { name: "shared workspace SSH key" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Connect repository" })).toBeNull();
  expect(screen.getByRole("button", { name: "Save a checkpoint now" })).toBeVisible();
  expect(screen.getByText("Show model requests")).toBeVisible();
  expect(screen.getByRole("button", { name: "Delete test" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Delete partial" })).toBeNull();
  await router.navigate({
    to: "/workspaces/$node/$workspace/settings",
    params: { node: "node-one", workspace: "partial" },
  });
  expect(await screen.findByText(/Incomplete workspace: clean up/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Delete partial" })).toBeNull();
});

it("routes Delete from the actions menu to the danger zone", async () => {
  stub();
  const router = mount("/workspaces/node-one/test/setup");
  fireEvent.click(await screen.findByRole("button", { name: "More actions" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Delete workspace…" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/workspaces/node-one/test/settings"));
  expect(router.state.location.hash).toBe("danger-zone");
  expect(await screen.findByRole("button", { name: "Delete test" })).toBeVisible();
  await waitFor(() => expect(screen.getByRole("heading", { name: "Danger zone" })).toHaveFocus());
});

it("moves focus to the danger zone when Delete is chosen on the Settings tab", async () => {
  stub();
  mount("/workspaces/node-one/test/settings");
  expect(await screen.findByRole("heading", { name: "Danger zone" })).not.toHaveFocus();
  fireEvent.click(screen.getByRole("button", { name: "More actions" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Delete workspace…" }));
  await waitFor(() => expect(screen.getByRole("heading", { name: "Danger zone" })).toHaveFocus());
});

it("keeps the Instructions and Network tabs deep-linkable", async () => {
  stub();
  mount("/workspaces/node-one/test/network");
  expect(await screen.findByLabelText("Allow internet")).toBeVisible();
  expect(await screen.findByText("10.231.20.30")).toBeVisible();
  expect(screen.getByText("No dedicated public IP")).toBeVisible();
  expect(screen.getByRole("link", { name: "Network" })).toHaveAttribute("aria-current", "page");
  cleanup();
  stub();
  mount("/workspaces/node-one/test/agent-context");
  expect(await screen.findByRole("heading", { name: "Skills" })).toBeVisible();
  const global = screen.getAllByRole("link", { name: "Global instructions" });
  expect(global.length).toBeGreaterThan(0);
  for (const link of global) expect(link).toHaveAttribute("href", "/settings/agent-defaults");
  expect(screen.queryByRole("heading", { name: "MCP servers" })).toBeNull();
});

it("opens Windows instructions and skills on nodes that support delivery", async () => {
  const fetch = stub({ windowsContext: true });
  mount("/workspaces/node-one/test/setup?kind=windows");
  expect(await screen.findByText("Connect over SSH")).toBeVisible();
  expect(screen.getByText(/windows-ssh test.*HostKeyAlias=veg-windows-node-one-test/)).toBeInTheDocument();
  const link = screen.getByRole("link", { name: "Instructions" });
  expect(link).toHaveAttribute("href", "/workspaces/node-one/test/agent-context?kind=windows");
  fireEvent.click(link);
  expect(await screen.findByRole("heading", { name: "Skills" })).toBeVisible();
  expect(screen.getByText(/Managed skills update while you are signed into Windows/)).toBeVisible();
  expect(fetch.mock.calls.some(([url]) => url.endsWith("/skills"))).toBe(false);
});

it("opens and starts the Windows workspace when Ubuntu has the same name", async () => {
  const fetch = stub();
  const router = mount("/workspaces/node-one/test/?kind=windows");
  expect(await screen.findByText("sudo incus console test --type=vga")).toBeVisible();
  expect(router.state.location.pathname).toBe("/workspaces/node-one/test/setup");
  const tabs = within(screen.getByRole("navigation", { name: "Workspace sections" }));
  expect(tabs.queryByRole("link", { name: "Instructions" })).toBeNull();
  expect(tabs.getByRole("link", { name: "Settings" })).toHaveAttribute(
    "href",
    "/workspaces/node-one/test/settings?kind=windows",
  );
  fireEvent.click(screen.getByRole("button", { name: "Start workspace test" }));
  expect(await screen.findByText("Workspace test started.")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/start?kind=windows",
    expect.objectContaining({ method: "POST" }),
  );
  fireEvent.click(tabs.getByRole("link", { name: "Network" }));
  expect(await screen.findByText("No network adapter attached.")).toBeVisible();
  expect(screen.getAllByText("Not assigned")).toHaveLength(2);
  expect(screen.queryByLabelText("Allow internet")).toBeNull();
  expect(fetch.mock.calls.some(([url]) => url.endsWith("/network"))).toBe(false);
});

it("prepares deletion for Windows when Ubuntu has the same name", async () => {
  const fetch = stub();
  mount("/workspaces/node-one/test/setup?kind=windows");
  fireEvent.click(await screen.findByRole("button", { name: "More actions" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: /Delete workspace/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Delete test" }));
  expect(screen.getByText(/Windows VM, its data disk and all snapshots/)).toBeVisible();
  fireEvent.change(screen.getByLabelText("Type test to confirm"), { target: { value: "test" } });
  fireEvent.click(screen.getByRole("button", { name: "Prepare permanent deletion" }));
  await waitFor(() =>
    expect(fetch).toHaveBeenCalledWith(
      "/owner/nodes/node-one/workspace-delete",
      expect.objectContaining({ method: "POST", body: JSON.stringify({ workspace: "test", windows: true }) }),
    ),
  );
});

it("shows the reserved address and owner access switches for a networked Windows workspace", async () => {
  const fetch = stub({ networkedWindows: true });
  mount("/workspaces/node-one/test/network?kind=windows");
  expect(await screen.findByText("10.231.20.30")).toBeVisible();
  expect(screen.getByLabelText("Allow internet")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/network?kind=windows",
    expect.objectContaining({ method: "GET" }),
  );
  vi.stubGlobal("confirm", () => true);
  fireEvent.click(screen.getByLabelText("Allow internet"));
  expect(
    await screen.findByText("Network settings saved. Start the workspace again to continue."),
  ).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/network?kind=windows",
    expect.objectContaining({
      method: "POST",
      body: JSON.stringify({ other_workspaces: false, local_network: true, internet: true }),
    }),
  );
});

it("fetches the Windows initial password only when the owner reveals it", async () => {
  const fetch = stub({ state: "Running", unattendedWindows: true });
  mount("/workspaces/node-one/test/setup?kind=windows");
  const reveal = await screen.findByRole("button", { name: "Show initial password" });
  expect(screen.getByRole("heading", { name: "Open this workspace in T3 Code" })).toBeVisible();
  expect(screen.getByRole("heading", { name: "Sign in to T3" })).toBeVisible();
  expect(await screen.findByRole("button", { name: "Sign in to T3 Connect" })).toBeVisible();
  expect(screen.queryByRole("button", { name: /Allow T3 Connect/ })).toBeNull();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/t3-login",
    expect.objectContaining({ method: "GET" }),
  );
  expect(fetch.mock.calls.some(([url]) => url.endsWith("/windows-initial-password"))).toBe(false);
  fireEvent.click(reveal);
  expect(await screen.findByText("test-only-password")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/workspaces/test/windows-initial-password",
    expect.objectContaining({ method: "GET", cache: "no-store" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Hide password" }));
  expect(screen.queryByText("test-only-password")).toBeNull();
});

it("reports a missing workspace without inventing a page for it", async () => {
  stub();
  mount("/workspaces/node-one/missing/setup");
  expect(await screen.findByText(/Workspace not found/)).toBeVisible();
  expect(screen.getByRole("heading", { name: "Workspace", level: 1 })).toBeVisible();
  expect(screen.queryByRole("navigation", { name: "Workspace sections" })).toBeNull();
});

it("names system disk replacement separately and confirms before using the signed-refresh endpoint", async () => {
  const fetcher = stub();
  mount("/workspaces/node-one/test/settings");
  const button = await screen.findByRole("button", { name: "Replace system disk…" });
  expect(screen.getByText(/Update agent CLIs inside the workspace/)).toBeVisible();
  expect(screen.getByText(/A checkpoint comes first. Then the workspace stops/)).toBeVisible();
  expect(screen.queryByRole("combobox")).toBeNull();
  fireEvent.click(button);
  expect(fetcher.mock.calls.some(([url]) => url === "/owner/updates/packages")).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Stop workspace and replace system disk" }));
  await screen.findByText(/System disk replaced/);
  const call = fetcher.mock.calls.find(([url]) => url === "/owner/updates/packages");
  expect(call).toBeDefined();
  const options = call![1]!;
  expect(JSON.parse(String(options.body))).toEqual({ node: "node-one", workspace: "test" });
  expect(options.method).toBe("POST");
});

it("refreshes the workspace listing after a package request fails after stopping it", async () => {
  let stopped = false;
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => {
    if (url === "/owner/updates/packages" && options?.method === "POST") {
      stopped = true;
      return { ok: false, status: 500, text: async () => "Refresh interrupted" };
    }
    return {
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "node-one", name: "Carrot", state: "Ready" }]
          : url.endsWith("/start-work")
            ? { workspaces: [{ ...workspace, state: stopped ? "Stopped" : "Running" }] }
            : {},
    };
  });
  vi.stubGlobal("fetch", fetcher);
  mount("/workspaces/node-one/test/settings");
  fireEvent.click(await screen.findByRole("button", { name: "Replace system disk…" }));
  const count = () => fetcher.mock.calls.filter(([url]) => url.endsWith("/start-work")).length;
  const before = count();
  fireEvent.click(screen.getByRole("button", { name: "Stop workspace and replace system disk" }));
  await screen.findByText("System disk not replaced: Hub error 500");
  await waitFor(() => expect(count()).toBeGreaterThan(before));
  expect(await screen.findByText("Stopped")).toBeVisible();
  expect(screen.getByRole("button", { name: "Replace system disk…" })).toBeEnabled();
});

it("carries the machine's refusal reason for system disk replacement", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options?: RequestInit) =>
      url === "/owner/updates/packages" && options?.method === "POST"
        ? { ok: false, status: 409, text: async () => "workspace has active task bindings; stop tasks" }
        : {
            ok: true,
            json: async () =>
              url === "/owner/nodes"
                ? [{ node: "node-one", name: "Carrot", state: "Ready" }]
                : url.endsWith("/start-work")
                  ? { workspaces: [workspace] }
                  : {},
          },
    ),
  );
  mount("/workspaces/node-one/test/settings");
  fireEvent.click(await screen.findByRole("button", { name: "Replace system disk…" }));
  fireEvent.click(screen.getByRole("button", { name: "Stop workspace and replace system disk" }));
  expect(
    await screen.findByText("System disk not replaced: workspace has active task bindings; stop tasks"),
  ).toBeVisible();
});

it("lists checkpoints, prepares a restore for approval and links a frosted machine to thaw", async () => {
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => ({
    ok: true,
    json: async () =>
      url === "/owner/nodes"
        ? [{ node: "node-one", name: "Carrot", state: "Ready" }]
        : url.endsWith("/start-work")
          ? { frozen: true, workspaces: [workspace] }
          : url.endsWith("/snapshots")
            ? { scope: "local", snapshots: [{ name: "tenant-1-0", kind: "tenant", created: 1, expires: 2 }] }
            : options?.method === "POST" && url.endsWith("/restore")
              ? { operation: { kind: "restore" }, digest: "d" }
              : {},
  }));
  vi.stubGlobal("fetch", fetcher);
  mount("/workspaces/node-one/test/settings");
  const thaw = await screen.findAllByRole("link", { name: "Thaw this machine" });
  expect(thaw[0]).toHaveAttribute("href", "/machines#machine-node-one");
  fireEvent.click(await screen.findByRole("button", { name: /^Restore checkpoint from/ }));
  expect(await screen.findByRole("link", { name: "Review in Approvals" })).toHaveAttribute(
    "href",
    "/settings/approvals",
  );
  const restore = fetcher.mock.calls.find(([url]) => url.endsWith("/restore"));
  expect(restore?.[0]).toBe("/owner/nodes/node-one/workspaces/test/restore");
  expect(JSON.parse(String(restore?.[1]?.body))).toEqual({ snapshot: "tenant-1-0" });
});

/** A machine the hub is still waiting on for a start of "test", and the page of that workspace. */
async function starting(kind?: "windows") {
  const machine = { state: "Ready", frozen: false };
  const json = (body: unknown) => new Response(JSON.stringify(body));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/nodes") return json([{ node: "node-one", name: "Carrot", state: machine.state }]);
      if (!url.endsWith("/start-work")) return json({});
      return machine.state === "Offline"
        ? new Response("node is offline", { status: 503 })
        : json({
            frozen: machine.frozen,
            // A frosted machine keeps reporting its VMs as running.
            [kind ? "windows_pilots" : "workspaces"]: [
              { ...workspace, state: machine.frozen ? "Running" : "Stopped" },
            ],
            operations: [{ workspace: "test", action: "start", started_at: 1, waited: 5 }],
          });
    }),
  );
  const client = mount(`/workspaces/node-one/test/setup${kind ? "?kind=windows" : ""}`).options.context
    .queryClient;
  const title = (await screen.findByRole("heading", { level: 1, name: "test" })).parentElement!;
  await waitFor(() => expect(title).toHaveTextContent("Starting…"));
  return {
    machine,
    title,
    again: () =>
      act(() =>
        Promise.all([
          client.invalidateQueries({ queryKey: ["nodes"] }),
          client.invalidateQueries({ queryKey: ["start-work"] }),
        ]),
      ),
  };
}

it("says a machine is offline while a start on it is still being followed", async () => {
  const { machine, title, again } = await starting();
  // The machine dies under the start.
  machine.state = "Offline";
  await again();
  expect(await screen.findByText(/Carrot is offline\./)).toBeVisible();
  expect(title).toHaveTextContent("Starting…");
});

it.each([undefined, "windows"] as const)(
  "says Frosted over a start that a frost overtook, and claims no more than that (%s)",
  async (kind) => {
    const { machine, title, again } = await starting(kind);
    expect(screen.getByText(/This workspace is starting/)).toBeVisible();
    machine.frozen = true;
    await again();
    await waitFor(() => expect(title).toHaveTextContent("Frosted"));
    expect(title).not.toHaveTextContent("Starting…");
    expect(screen.queryByText(/This workspace is starting/)).toBeNull();
    // The machine calls itself frosted before it has stopped anything.
    expect(screen.getByRole("link", { name: "Thaw this machine" }).closest("p")).toHaveTextContent(
      /^Carrot is frosted\. Thaw this machine$/,
    );
  },
);
