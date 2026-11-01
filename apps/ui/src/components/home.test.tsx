import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { Home } from "./home";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("renders the owner console and labelled controls", () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("heading", { name: "Canopy" })).toBeVisible();
  expect(screen.getByLabelText("Bed identity")).toBeVisible();
});

it("retains the public credential ID across remounts and isolates malformed rows", async () => {
  localStorage.setItem("veg-public-credential-id", "AQ");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [null] }));
  const { unmount } = render(
    <QueryClientProvider client={new QueryClient()}>
      <Home />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Malformed queue item. Refusing to sign this item.")).toBeVisible();
  expect(screen.getAllByRole("heading", { name: "Canopy" }).length).toBeGreaterThan(0);
  expect(
    screen
      .getAllByLabelText(/public credential ID/i)
      .some((input) => (input as HTMLInputElement).value === "AQ"),
  ).toBe(true);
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
      return { ok: true, json: async () => (approved ? [] : [{ node: "node-a", canonical: pending }]) };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home />
    </QueryClientProvider>,
  );
  const { fireEvent, waitFor } = await import("@testing-library/react");
  fireEvent.click(await screen.findByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull());
  expect(
    screen.getAllByRole("status").some((region) => region.textContent?.includes('"tokens":"revoked"')),
  ).toBe(true);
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
      <Home />
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText("Bed identity"), { target: { value: "node-a" } });
  expect(await screen.findByText("Task_1 — paused")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Prepare clear pause for Task_1" }));
  await waitFor(() =>
    expect(fetch).toHaveBeenCalledWith(
      "/owner/nodes/node-a/tasks/Task_1/clear-pause",
      expect.objectContaining({ method: "POST" }),
    ),
  );
  expect(fetch.mock.calls.filter(([, options]) => options.method === "POST")).toHaveLength(1);
  expect(screen.getByRole("heading", { name: "Approvals & change sets" })).toHaveFocus();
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
      <Home />
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText("Bed identity"), { target: { value: "node-a" } });
  fireEvent.click(await screen.findByRole("button", { name: "Prepare clear pause for task" }));
  expect(await screen.findByText(/Hub error 409/)).toBeVisible();
  expect(screen.getByText("task — paused")).toBeVisible();
});
