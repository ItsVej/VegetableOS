import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { T3Connect } from "./t3-connect";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
const mount = (enabled: boolean) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <T3Connect node="node-one" workspace="demo" enabled={enabled} />
    </QueryClientProvider>,
  );

it.each([true, false])("applies the owner's T3 Connect choice directly (%s)", async (enabled) => {
  const fetch = vi.fn(async () => ({ ok: true, json: async () => ({ status: "ok" }) }));
  vi.stubGlobal("fetch", fetch);
  mount(enabled);
  expect(screen.getByText(enabled ? "Allowed" : "Not allowed")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: enabled ? "Turn off T3 Connect" : "Allow T3 Connect" }));
  expect(
    await screen.findByText(
      enabled
        ? "T3 Connect turned off. The workspace is stopped."
        : "T3 Connect allowed. Start the workspace, then sign in below.",
    ),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: "Review in Approvals" })).toBeNull();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/t3-connect",
    expect.objectContaining({
      method: "POST",
      body: JSON.stringify({ workspace: "demo", enabled: !enabled }),
    }),
  );
  expect(screen.queryByText(/curl/)).toBeNull();
});

it("links to Approvals when an older machine still returns a passkey operation", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: true, json: async () => ({ operation: { kind: "t3-connect" }, digest: "d" }) })),
  );
  mount(false);
  fireEvent.click(screen.getByRole("button", { name: "Allow T3 Connect" }));
  expect(await screen.findByRole("link", { name: "Review in Approvals" })).toHaveAttribute(
    "href",
    "/approvals",
  );
});

it("reports the machine's refusal without claiming success", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: false, status: 409, text: async () => "workspace restore pending" })),
  );
  mount(false);
  fireEvent.click(screen.getByRole("button", { name: "Allow T3 Connect" }));
  expect(await screen.findByText("T3 Connect was not changed: workspace restore pending")).toBeVisible();
  expect(screen.queryByRole("link", { name: "Review in Approvals" })).toBeNull();
});
