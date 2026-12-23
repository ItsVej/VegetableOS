import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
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
  const opener = screen.getAllByRole("button", { name: "View machine" })[1]!;
  opener.focus();
  fireEvent.click(opener);
  expect(screen.getByRole("complementary", { name: "Machine details" })).toHaveFocus();
  expect(screen.getAllByRole("heading", { name: "Workspaces" })).toHaveLength(1);
  // Thaw and frost are asked of the machine itself, so an offline one offers neither.
  expect(screen.queryByRole("heading", { name: "Frost and thaw" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Close machine details" }));
  expect(opener).toHaveFocus();
  fireEvent.click(screen.getAllByRole("button", { name: "View machine" })[0]!);
  expect(screen.getByRole("heading", { name: "Frost and thaw" })).toBeVisible();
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
            ? {
                points: [{ observed_at: Date.now() / 1000, metrics: laptop ? { battery_percent: 17 } : {} }],
                workspaces: [],
              }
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

it("offers no Start on the card of a workspace its machine froze", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url.endsWith("/start-work")
          ? {
              frozen: true,
              workspaces: [
                { name: "notes", delete_blocked_reason: null, state: "Frozen", size: "64GiB" },
                { name: "spare", delete_blocked_reason: null, state: "Stopped", size: "64GiB" },
              ],
            }
          : {},
    })),
  );
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" machine="Carrot" />
    </QueryClientProvider>,
  );
  // The owner's word for it, and nothing to press that the machine would refuse.
  const card = (await screen.findByRole("link", { name: "notes" })).closest("li")!;
  expect(card).toHaveTextContent("Frosted");
  expect(screen.queryByRole("button", { name: "Start workspace notes" })).toBeNull();
  // A stopped one keeps its button, but the machine starts nothing until it is thawed.
  expect(screen.getByRole("button", { name: "Start workspace spare" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Start workspace spare" })).toBeDisabled();
});

it("shows a Windows workspace on a frosted machine as Frosted, with nothing to stop", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url.endsWith("/start-work")
          ? {
              // What a real machine answers after a frost: frozen, and each VM still "Running".
              frozen: true,
              workspaces: [{ name: "notes", delete_blocked_reason: null, state: "Running", size: "64GiB" }],
              windows_pilots: [{ name: "win11", state: "Running" }],
            }
          : {},
    })),
  );
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" machine="Carrot" />
    </QueryClientProvider>,
  );
  for (const name of ["notes", "win11"]) {
    const card = (await screen.findByRole("link", { name })).closest("li")!;
    expect(card).toHaveTextContent("Frosted");
    expect(card).not.toHaveTextContent("Running");
  }
  expect(screen.getByRole("button", { name: "Stop workspace win11" })).toBeDisabled();
});

it("stops saying a workspace is starting once its machine has long settled", async () => {
  const listing = (waited: number) => ({
    workspaces: [{ name: "shop", delete_blocked_reason: null, state: "Stopped", size: "64GiB" }],
    operations: [{ workspace: "shop", action: "start", started_at: 1, waited }],
  });
  let waited = 60;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => (url.endsWith("/start-work") ? listing(waited) : {}),
    })),
  );
  const { Workspaces } = await import("./nodes");
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <Workspaces node="node-one" machine="Carrot" />
    </QueryClientProvider>,
  );
  const card = (await screen.findByRole("link", { name: "shop" })).closest("li")!;
  expect(card).toHaveTextContent("Starting…");
  expect(screen.getByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
  // Seven minutes on the hub's own count: the machine restarted midway and will never answer.
  waited = 420;
  await act(() => client.invalidateQueries({ queryKey: ["start-work", "node-one"] }));
  // The pill and the button agree again.
  await waitFor(() => expect(screen.getByRole("button", { name: "Start workspace shop" })).toBeEnabled());
  expect(card).toHaveTextContent("Stopped");
  expect(card).not.toHaveTextContent("Starting…");
});

/** A machine with one stopped workspace, as the hub answers for it while it lives and after. */
function mortal(operations: unknown[] = []) {
  const machine = { alive: true };
  const json = (body: unknown) => new Response(JSON.stringify(body));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options?: RequestInit) => {
      // A start the machine never answers.
      if (options?.method === "POST") return new Promise<Response>(() => {});
      if (url === "/owner/nodes")
        return json([{ node: "node-one", name: "Carrot", state: machine.alive ? "Ready" : "Offline" }]);
      if (!url.endsWith("/start-work")) return json({});
      return machine.alive
        ? json({
            workspaces: [{ name: "shop", delete_blocked_reason: null, state: "Stopped", size: "64GiB" }],
            operations,
          })
        : new Response("node is offline", { status: 503 });
    }),
  );
  return machine;
}

it("does not say 'Starting…' for as long as a machine that died mid-start stays away", async () => {
  // The last listing the machine gave keeps saying the hub had waited a minute. How old that
  // listing is counts too, on this device's own clock.
  const machine = mortal([{ workspace: "shop", action: "start", started_at: 1, waited: 60 }]);
  const { Workspaces } = await import("./nodes");
  const client = new QueryClient();
  const clock = vi.spyOn(Date, "now");
  try {
    render(
      <QueryClientProvider client={client}>
        <Workspaces node="node-one" machine="Carrot" />
      </QueryClientProvider>,
    );
    const card = (await screen.findByRole("link", { name: "shop" })).closest("li")!;
    expect(card).toHaveTextContent("Starting…");
    const died = Date.now();
    machine.alive = false;
    await act(() => client.invalidateQueries());
    const later = (seconds: number) => {
      clock.mockReturnValue(died + seconds * 1000);
      act(() => void document.dispatchEvent(new Event("visibilitychange")));
    };
    // Four minutes of silence after a minute's wait: a start may still take that long.
    later(240);
    expect(card).toHaveTextContent("Starting…");
    // Past six minutes in all, it is the last known state again, and the outage is what is said.
    later(310);
    await waitFor(() => expect(card).not.toHaveTextContent("Starting…"));
    expect(card).toHaveTextContent("Stopped");
    expect(screen.getByRole("button", { name: "Start workspace shop" })).toBeEnabled();
    expect(screen.getByText(/Carrot stopped answering 5 min ago/)).toBeVisible();
  } finally {
    clock.mockRestore();
  }
});

it("says an offline machine stopped answering, not that it is busy with what this browser asked", async () => {
  const machine = mortal();
  const { Workspaces } = await import("./nodes");
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <Workspaces node="node-one" machine="Carrot" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Start workspace shop" }));
  await screen.findByRole("button", { name: "Starting workspace shop" });
  // Too busy to answer, as far as anyone knows.
  machine.alive = false;
  await act(() => client.invalidateQueries({ queryKey: ["start-work", "node-one"] }));
  expect(await screen.findByText(/Carrot is busy starting shop/)).toBeVisible();
  // The hub now calls it offline: it is not busy, it is gone.
  await act(() => client.invalidateQueries());
  await waitFor(() => expect(screen.queryByText(/is busy starting/)).toBeNull());
  expect(screen.getByText(/Carrot stopped answering/)).toBeVisible();
});

it("shows Frosted, not Starting…, for a start that a frost overtook", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url.endsWith("/start-work")
          ? {
              frozen: true,
              workspaces: [{ name: "shop", delete_blocked_reason: null, state: "Running", size: "64GiB" }],
              windows_pilots: [{ name: "win-desk", state: "Stopped" }],
              // The hub is still waiting on both starts when the frost comes.
              operations: [
                { workspace: "shop", action: "start", started_at: 1, waited: 20 },
                { workspace: "win-desk", action: "start", started_at: 1, waited: 20 },
              ],
            }
          : {},
    })),
  );
  const { Workspaces } = await import("./nodes");
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Workspaces node="node-one" machine="Carrot" newWorkspace />
    </QueryClientProvider>,
  );
  const card = (await screen.findByRole("link", { name: "shop" })).closest("li")!;
  expect(card).toHaveTextContent("Frosted");
  expect(card).not.toHaveTextContent("Starting…");
  const windows = screen.getByRole("link", { name: "win-desk" }).closest("li")!;
  expect(windows).not.toHaveTextContent("Starting…");
  expect(screen.queryByRole("button", { name: /^Starting workspace/ })).toBeNull();
  expect(screen.getByRole("button", { name: "Start workspace win-desk" })).toBeDisabled();
  // The note says what is known. A machine calls itself frosted before it has stopped anything.
  const note = screen.getByRole("link", { name: "Thaw Carrot" }).closest("p")!;
  expect(note).toHaveTextContent(/^This machine is frosted\. Thaw Carrot$/);
});

it("lets go of a Windows create nobody answered for once it is listed under its own name", async () => {
  const pilots: { name: string; state: string }[] = [];
  const setup = {
    template: "ubuntu-26.04-v1",
    defaults: { size_gib: 64, vcpu: 4, memory_gib: 8 },
    capacity: { size_gib: 100, vcpu: 8, memory_gib: 16 },
    chatgpt: { state: "done", reason: "" },
    t3: { state: "unavailable", reason: "" },
    windows_template: { id: "windows-11-pro", system_disk_gib: 72, unattended: true, license_review: true },
  };
  let answer: (response: unknown) => void = () => {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options?: RequestInit) =>
      options?.method === "POST"
        ? new Promise((resolve) => (answer = resolve))
        : {
            ok: true,
            json: async () =>
              url.endsWith("/start-work") ? { ...setup, workspaces: [], windows_pilots: [...pilots] } : [],
          },
    ),
  );
  const { Workspaces } = await import("./nodes");
  const client = new QueryClient();
  const page = (createOpen: boolean) => (
    <QueryClientProvider client={client}>
      <Workspaces node="node-one" machine="Carrot" createOpen={createOpen} />
    </QueryClientProvider>
  );
  const view = render(page(true));
  fireEvent.change(await screen.findByLabelText("Operating system"), { target: { value: "windows" } });
  fireEvent.change(screen.getByLabelText("Workspace name"), { target: { value: "demo" } });
  fireEvent.click(screen.getByRole("checkbox", { name: /I accept the Windows/ }));
  fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
  await screen.findByRole("button", { name: "Creating…" });
  view.rerender(page(false));
  // The machine lists a Windows workspace as win-<name>: that is the name to say and to wait for.
  expect(await screen.findByText(/Creating win-demo\./)).toBeVisible();
  await act(async () => answer({ ok: false, status: 524, text: async () => "<html>timeout</html>" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "No answer yet. win-demo may still be being created.",
  );
  expect(client.getQueryData(["create-refused", "node-one"])).toMatchObject({ name: "win-demo" });
  pilots.push({ name: "win-demo", state: "Stopped" });
  await act(() => client.invalidateQueries({ queryKey: ["start-work", "node-one"] }));
  expect(await screen.findByRole("link", { name: "win-demo" })).toBeVisible();
  await waitFor(() => expect(screen.queryByText(/may still be being created/)).toBeNull());
  expect(client.getQueryData(["create-refused", "node-one"])).toBeNull();
});

it("lets go of 'may still be being created' once the workspace is in the list", async () => {
  const listed: { name: string; delete_blocked_reason: null; state: string; size: string }[] = [];
  const setup = {
    template: "ubuntu-26.04-v1",
    defaults: { size_gib: 64, vcpu: 4, memory_gib: 8 },
    capacity: { size_gib: 100, vcpu: 8, memory_gib: 16 },
    chatgpt: { state: "done", reason: "" },
    t3: { state: "unavailable", reason: "" },
  };
  let answer: (response: unknown) => void = () => {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options?: RequestInit) =>
      options?.method === "POST"
        ? new Promise((resolve) => (answer = resolve))
        : {
            ok: true,
            json: async () => (url.endsWith("/start-work") ? { ...setup, workspaces: [...listed] } : []),
          },
    ),
  );
  const { Workspaces } = await import("./nodes");
  const client = new QueryClient();
  const page = (createOpen: boolean) => (
    <QueryClientProvider client={client}>
      <Workspaces node="node-one" machine="Carrot" createOpen={createOpen} />
    </QueryClientProvider>
  );
  const view = render(page(true));
  fireEvent.change(await screen.findByLabelText("Workspace name"), { target: { value: "demo" } });
  fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
  await screen.findByRole("button", { name: "Creating…" });
  // The owner closes the form. A proxy then gives up on the request long before the create ends.
  view.rerender(page(false));
  await act(async () => answer({ ok: false, status: 524, text: async () => "<html>timeout</html>" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "No answer yet. demo may still be being created.",
  );
  // The machine finishes: the workspace is in the list, and the doubt has nothing left to say.
  listed.push({ name: "demo", delete_blocked_reason: null, state: "Stopped", size: "64GiB" });
  await act(() => client.invalidateQueries({ queryKey: ["start-work", "node-one"] }));
  expect(await screen.findByRole("link", { name: "demo" })).toBeVisible();
  await waitFor(() => expect(screen.queryByText(/may still be being created/)).toBeNull());
  expect(client.getQueryData(["create-refused", "node-one"])).toBeNull();
});

it("says a refusal once: in the form that is open, or in the list until it is dismissed", async () => {
  const setup = {
    template: "ubuntu-26.04-v1",
    defaults: { size_gib: 64, vcpu: 4, memory_gib: 8 },
    capacity: { size_gib: 100, vcpu: 8, memory_gib: 16 },
    workspaces: [],
    chatgpt: { state: "done", reason: "" },
    t3: { state: "unavailable", reason: "" },
  };
  let answer: (response: unknown) => void = () => {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options?: RequestInit) =>
      options?.method === "POST"
        ? new Promise((resolve) => (answer = resolve))
        : { ok: true, json: async () => (url.endsWith("/start-work") ? setup : []) },
    ),
  );
  const refusal = { ok: false, status: 409, text: async () => "Not enough storage for this workspace." };
  const { Workspaces } = await import("./nodes");
  const client = new QueryClient();
  const page = (createOpen: boolean) => (
    <QueryClientProvider client={client}>
      <Workspaces node="node-one" machine="Carrot" createOpen={createOpen} />
    </QueryClientProvider>
  );
  const create = async () => {
    fireEvent.change(await screen.findByLabelText("Workspace name"), { target: { value: "demo" } });
    fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
    await screen.findByRole("button", { name: "Creating…" });
  };
  const view = render(page(true));
  // Refused while the form is open: the form says why, and closing it does not say it again.
  await create();
  await act(async () => answer(refusal));
  expect(await screen.findByRole("alert")).toHaveTextContent(/^Not enough storage for this workspace\.$/);
  view.rerender(page(false));
  await waitFor(() => expect(screen.queryByText(/Not enough storage/)).toBeNull());
  // Refused after the form was closed: the list says which workspace, until the owner has read it.
  view.rerender(page(true));
  await create();
  view.rerender(page(false));
  await act(async () => answer(refusal));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "demo was not created. Not enough storage for this workspace.",
  );
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  await waitFor(() => expect(screen.queryByText(/Not enough storage/)).toBeNull());
});

it("links an opted-in Windows pilot to its setup page", async () => {
  // The machine reports the workspace as running once it has been started.
  let state = "Stopped";
  const fetch = vi.fn(async (url: string) => {
    if (url.endsWith("/start?kind=windows")) state = "Running";
    return {
      ok: true,
      json: async () =>
        url.endsWith("/start-work")
          ? { workspaces: [], windows_pilots: [{ name: "win11-pilot", state }] }
          : [],
    };
  });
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
  expect(screen.getByRole("link", { name: "win11-pilot" })).toHaveAttribute(
    "href",
    "/workspaces/aubergine/win11-pilot/setup?kind=windows",
  );
  fireEvent.click(screen.getByRole("button", { name: "Start workspace win11-pilot" }));
  await screen.findByText("Workspace win11-pilot started.");
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/aubergine/workspaces/win11-pilot/start?kind=windows",
    expect.objectContaining({ method: "POST" }),
  );
});

it("says so when the machine answers but cannot list its workspaces", async () => {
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
  expect(await screen.findByText(/could not list its workspaces/)).toHaveAttribute("role", "alert");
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
      <Nodes />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("1 workspace")).toBeVisible();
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
  expect(await screen.findByText("partial uses the whole machine")).toBeVisible();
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
      <Nodes />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("1 paused")).toBeVisible();
  expect(screen.queryByRole("complementary", { name: "Machine details" })).toBeNull();
});
