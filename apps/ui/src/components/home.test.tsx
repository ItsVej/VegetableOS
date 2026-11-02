import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Home } from "./home";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("renders the owner console and labelled controls", () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("heading", { name: "Settings" })).toBeVisible();
  expect(screen.getByLabelText("Machine identity")).toBeInTheDocument();
});

it("retains the public credential ID across remounts and isolates malformed rows", async () => {
  localStorage.setItem("veg-public-credential-id", "AQ");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [null] }));
  const { unmount } = render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Change from hub")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  // The malformed row still opens and explains why nothing can be signed.
  fireEvent.click(screen.getByText("Change from hub"));
  expect(await screen.findByRole("alert")).toHaveTextContent(/Refusing to sign/);
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Approvals" })).toBeVisible();
  unmount();
  localStorage.clear();
});

it("keeps the node result visible after the approval card disappears on refresh", async () => {
  const { webcrypto } = await import("node:crypto");
  vi.stubGlobal("crypto", webcrypto);
  const { hex, operationDigest } = await import("@/lib/approval");
  const passkey = await import("@/lib/passkey");
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: { epoch: "ab".repeat(32) },
    id: Array(32).fill(1),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  const pending = { operation, digest: hex(await operationDigest(operation)) };
  let approved = false;
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", authenticatorData: "AQ", signature: "AQ", userHandle: null },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url, options) => {
      if (options.method === "POST") {
        approved = true;
        return { ok: true, json: async () => ({ status: "thawed", tokens: "revoked" }) };
      }
      return {
        ok: true,
        json: async () =>
          approved
            ? [
                {
                  node: "node-a",
                  canonical: {
                    ...pending,
                    operation: {
                      ...operation,
                      kind: "clear-pause",
                      target: "remaining-task",
                      id: Array(32).fill(2),
                    },
                  },
                },
              ]
            : [{ node: "node-a", canonical: pending }],
      };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  const { fireEvent, waitFor } = await import("@testing-library/react");
  fireEvent.click(await screen.findByRole("button", { name: /Resume work on/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull());
  expect(
    screen.getAllByRole("status").some((region) => region.textContent?.includes('"tokens":"revoked"')),
  ).toBe(true);
  expect(await screen.findByRole("button", { name: /Resume remaining-task/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  vi.restoreAllMocks();
});

it("lists paused tasks and prepares a clear-pause approval without applying it", async () => {
  const { fireEvent, waitFor } = await import("@testing-library/react");
  const fetch = vi.fn(async (url: string, options: RequestInit) => ({
    ok: true,
    json: async () => (url.endsWith("/paused-tasks") ? ["Task_1"] : options.method === "POST" ? {} : []),
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByText("Advanced · Templates, recovery and passkeys"));
  fireEvent.change(screen.getByLabelText("Machine identity"), { target: { value: "node-a" } });
  expect(await screen.findByText("Task_1 — paused")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Prepare clear pause for Task_1" }));
  await waitFor(() =>
    expect(fetch).toHaveBeenCalledWith(
      "/owner/nodes/node-a/tasks/Task_1/clear-pause",
      expect.objectContaining({ method: "POST" }),
    ),
  );
  expect(fetch.mock.calls.filter(([, options]) => options.method === "POST")).toHaveLength(1);
  expect(screen.getByText("Ready to review in Approvals.")).toBeVisible();
});
it("shows preparation failure and leaves the task paused", async () => {
  const { fireEvent } = await import("@testing-library/react");
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options: RequestInit) => ({
      ok: options.method !== "POST",
      status: 409,
      json: async () => (url.endsWith("/paused-tasks") ? ["task"] : []),
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByText("Advanced · Templates, recovery and passkeys"));
  fireEvent.change(screen.getByLabelText("Machine identity"), { target: { value: "node-a" } });
  fireEvent.click(await screen.findByRole("button", { name: "Prepare clear pause for task" }));
  expect(await screen.findByText(/Hub error 409/)).toBeVisible();
  expect(screen.getByText("task — paused")).toBeVisible();
});

it("selects a notification's approval instead of the first queue item", async () => {
  const id = Array(32).fill(2);
  const operation = {
    kind: "clear-pause",
    node: "node-two",
    target: "second-task",
    parameters: {},
    id,
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  history.replaceState(null, "", `/approvals#approvals-${"02".repeat(32)}`);
  const original = HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => [
        {
          canonical: {
            operation: { ...operation, target: "first-task", id: Array(32).fill(1) },
            digest: "a".repeat(64),
          },
        },
        { canonical: { operation, digest: "b".repeat(64) } },
      ],
    }),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );
    const { waitFor } = await import("@testing-library/react");
    await waitFor(() =>
      expect(screen.getAllByRole("button", { pressed: true })[0]?.textContent).toContain("second-task"),
    );
  } finally {
    HTMLElement.prototype.scrollIntoView = original;
    history.replaceState(null, "", "/");
  }
});

it("keeps selection by ID across refreshes, ignores a stale hash, and clears a removed operation", async () => {
  const make = (byte: number, task: string) => ({
    canonical: {
      operation: {
        kind: "clear-pause",
        node: "node",
        target: task,
        parameters: {},
        id: Array(32).fill(byte),
        expires: Math.floor(Date.now() / 1000) + 300,
      },
      digest: "a".repeat(64),
    },
  });
  const one = make(1, "first-task"),
    two = make(2, "second-task"),
    three = make(3, "third-task");
  history.replaceState(null, "", `/approvals#approvals-${"01".repeat(32)}`);
  HTMLElement.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  client.setQueryData(["approvals"], [one, two]);
  render(
    <QueryClientProvider client={client}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(screen.getByText(/Clears the pause for first-task/)).toBeVisible());
  fireEvent.click(screen.getByRole("button", { name: /Resume second-task/ }));
  client.setQueryData(["approvals"], [three, one, two]);
  await waitFor(() => expect(screen.getByText(/Clears the pause for second-task/)).toBeVisible());
  client.setQueryData(["approvals"], [three, one]);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull());
  history.replaceState(null, "", "/");
});

it("formats approval expiry compactly without negative time", async () => {
  const { approvalTimeLeft } = await import("./home");
  expect(approvalTimeLeft(300, 6000)).toBe("4:54 left");
  expect(approvalTimeLeft(300, 300001)).toBe("0:00 left");
  expect(approvalTimeLeft(300, 298999)).toBe("0:02 left");
});
