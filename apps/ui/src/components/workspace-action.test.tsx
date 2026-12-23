import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { WorkspaceAction } from "./workspace-action";

afterEach(() => vi.unstubAllGlobals());
const view = (state: string) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceAction node="hub" name="kjjk" state={state} />
    </QueryClientProvider>,
  );

test.each([524, 502, 503, 504, 500])("a %i response leaves the start result unknown", async (status) => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("<html>Cloudflare</html>", { status })));
  view("Stopped");
  fireEvent.click(screen.getByRole("button", { name: "Start workspace kjjk" }));
  const alert = await screen.findByRole("alert");
  await waitFor(() => expect(alert).toHaveTextContent("Workspace result unknown: it may still be starting."));
  expect(alert).not.toHaveTextContent("Cloudflare");
});

test("closed hub conflicts are shown as sent", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(new Response("This workspace is already running.", { status: 409 })),
  );
  view("Stopped");
  fireEvent.click(screen.getByRole("button", { name: "Start workspace kjjk" }));
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent("This workspace is already running."),
  );
});

test("frozen and unknown states cannot be started or stopped", () => {
  for (const state of ["Frozen", "Error", ""]) {
    const { unmount } = view(state);
    expect(screen.getByRole("button")).toBeDisabled();
    unmount();
  }
});

/** The hub's listing as the test sets it, and the page as the machine's report changes. */
function followed(
  operations: { workspace: string; action: "start" | "stop"; started_at: number; waited: number }[],
) {
  const listing = { operations, frozen: false };
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(JSON.stringify({ workspaces: [], ...listing }))),
  );
  const client = new QueryClient();
  const page = (state: string) => (
    <QueryClientProvider client={client}>
      <WorkspaceAction node="hub" name="shop" state={state} />
    </QueryClientProvider>
  );
  const shown = render(page("Stopped"));
  return {
    show: (state: string) => shown.rerender(page(state)),
    list: async (next: typeof operations, frozen = false) => {
      Object.assign(listing, { operations: next, frozen });
      await act(() => client.invalidateQueries({ queryKey: ["start-work", "hub"] }));
    },
  };
}

test("a doubt about a start is taken back when the machine gets there after all", async () => {
  const now = Math.floor(Date.now() / 1000);
  const hub = followed([{ workspace: "shop", action: "start", started_at: now, waited: 0 }]);
  expect(await screen.findByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
  // The hub restarted and forgot the wait; the machine still says Stopped.
  await hub.list([]);
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent("Canopy could not confirm that shop started."),
  );
  // The machine finishes the start.
  hub.show("Running");
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Workspace shop started."));
  expect(screen.getByRole("alert")).toBeEmptyDOMElement();
});

test("a start the hub still lists long after its machine settled does not lock the button", async () => {
  const now = Math.floor(Date.now() / 1000);
  // Listed for seven minutes: the machine restarted midway and reports the workspace as stopped.
  followed([{ workspace: "shop", action: "start", started_at: now - 420, waited: 420 }]);
  await waitFor(() => expect(screen.getByRole("button", { name: "Start workspace shop" })).toBeEnabled());
  vi.unstubAllGlobals();
  // A start listed for a minute is still a start.
  followed([{ workspace: "shop", action: "start", started_at: now - 60, waited: 60 }]);
  expect(await screen.findByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
});

test("a device whose clock is wrong still follows a start: the hub counts the wait", async () => {
  // A start the hub has waited a minute for, seen from a device that runs ten minutes fast.
  vi.useFakeTimers({ shouldAdvanceTime: true, now: Date.now() + 600_000 });
  try {
    followed([
      { workspace: "shop", action: "start", started_at: Math.floor(Date.now() / 1000) - 660, waited: 60 },
    ]);
    expect(await screen.findByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
  } finally {
    vi.useRealTimers();
  }
});

test("'started' is news: it goes by itself, and at once when the machine is frosted", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const hub = followed([]);
    fireEvent.click(await screen.findByRole("button", { name: "Start workspace shop" }));
    // Said once the machine's own report agrees.
    await waitFor(() => expect(screen.getByRole("button", { name: "Start workspace shop" })).toBeEnabled());
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    hub.show("Running");
    expect(screen.getByRole("status")).toHaveTextContent("Workspace shop started.");
    // The owner frosts everything: the workspace is not running, whatever was said before.
    await hub.list([], true);
    await waitFor(() => expect(screen.getByRole("status")).toBeEmptyDOMElement());
    // Thawed within the same seconds, it is still true, and then it has been said.
    await hub.list([]);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Workspace shop started."));
    await act(() => vi.advanceTimersByTimeAsync(10_100));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  } finally {
    vi.useRealTimers();
  }
});

test("a frosted machine is asked to start or stop nothing", async () => {
  const hub = followed([]);
  expect(await screen.findByRole("button", { name: "Start workspace shop" })).toBeEnabled();
  await hub.list([], true);
  await waitFor(() => expect(screen.getByRole("button", { name: "Start workspace shop" })).toBeDisabled());
  hub.show("Running");
  expect(screen.getByRole("button", { name: "Stop workspace shop" })).toBeDisabled();
  await hub.list([]);
  await waitFor(() => expect(screen.getByRole("button", { name: "Stop workspace shop" })).toBeEnabled());
});

test("a start that a frost overtook is not 'Starting…': the machine is frosted", async () => {
  const start = { workspace: "shop", action: "start" as const, started_at: 1, waited: 20 };
  const hub = followed([start]);
  expect(await screen.findByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
  // The hub still waits on the start when the frost comes.
  await hub.list([start], true);
  const button = await screen.findByRole("button", { name: "Start workspace shop" });
  expect(button).toBeDisabled();
  expect(button).toHaveAttribute("aria-busy", "false");
  expect(button).toHaveTextContent(/^Start$/);
});

test("a start is given up by the age of a listing nobody has replaced", async () => {
  const clock = vi.spyOn(Date, "now");
  try {
    followed([{ workspace: "shop", action: "start", started_at: 1, waited: 60 }]);
    expect(await screen.findByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
    // The machine dies. Its last listing still says the hub had waited a minute.
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("node is offline", { status: 503 })));
    const died = Date.now();
    const later = (seconds: number) => {
      clock.mockReturnValue(died + seconds * 1000);
      act(() => void document.dispatchEvent(new Event("visibilitychange")));
    };
    later(290);
    expect(screen.getByRole("button", { name: "Starting workspace shop" })).toBeDisabled();
    later(310);
    await waitFor(() => expect(screen.getByRole("button", { name: "Start workspace shop" })).toBeEnabled());
    expect(screen.getByRole("alert")).toHaveTextContent("Canopy could not confirm that shop started.");
  } finally {
    clock.mockRestore();
  }
});
