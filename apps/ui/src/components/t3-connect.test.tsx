import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { T3Connect } from "./t3-connect";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it.each([true, false])("asks before requesting a passkey operation for T3 Connect (%s)", async (enabled) => {
  const fetch = vi.fn(async () => ({ ok: true, json: async () => ({}) }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <T3Connect node="node-one" workspace="demo" enabled={enabled} />
    </QueryClientProvider>,
  );
  expect(screen.getByText(enabled ? "On" : "Off")).toBeVisible();
  // Risk text is one click away, never in the way.
  expect(screen.getByText(/Any process in this workspace/)).not.toBeVisible();
  const opener = screen.getByRole("button", { name: enabled ? "Disable T3 Connect" : "Enable T3 Connect" });
  fireEvent.click(opener);
  expect(
    fetch.mock.calls.filter(
      (args) => (args as unknown[])[1] && ((args as unknown[])[1] as { method: string }).method === "POST",
    ),
  ).toHaveLength(0);
  expect(screen.getByText(`Before you ${enabled ? "disable" : "enable"} T3 Connect`)).toHaveFocus();
  if (enabled) {
    expect(screen.getByText(/Revoke the T3 login separately/)).toBeVisible();
  } else {
    expect(screen.getAllByText(/Any process in this workspace/)[0]).toBeVisible();
    expect(screen.getAllByText(/The T3 hosts are not bound/)[0]).toBeVisible();
    expect(screen.getAllByText(/The T3 hosts are not bound/)[0]).toHaveTextContent(
      "While T3 Connect is enabled, github.com accepts writes with guest-supplied credentials; during the one-hour install window, api.github.com and registry.npmjs.org do too.",
    );
    expect(screen.getAllByText(/Use a dedicated T3 account/)[0]).toBeVisible();
  }
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(opener).toHaveFocus();
  expect(
    fetch.mock.calls.filter(
      (args) => (args as unknown[])[1] && ((args as unknown[])[1] as { method: string }).method === "POST",
    ),
  ).toHaveLength(0);
  fireEvent.click(opener);
  fireEvent.click(screen.getByRole("button", { name: "Request approval" }));
  expect(await screen.findByText(/Review T3 Connect in Approvals/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Review in Approvals" })).toHaveAttribute("href", "/approvals");
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/node-one/t3-connect",
    expect.objectContaining({
      method: "POST",
      body: JSON.stringify({ workspace: "demo", enabled: !enabled }),
    }),
  );
  fireEvent.click(screen.getByText("Risks"));
  expect(screen.getByText(/Any process in this workspace/)).toBeVisible();
  if (enabled) {
    fireEvent.click(screen.getByText("Do it yourself instead"));
    expect(screen.getByText("t3 connect login --headless")).toBeVisible();
    expect(screen.getByText("t3 up --connect")).toBeVisible();
  } else {
    expect(screen.queryByText("Do it yourself instead")).not.toBeInTheDocument();
    expect(screen.queryByText("t3 connect login --headless")).not.toBeInTheDocument();
  }
});

it("reports a failed preparation without claiming approval", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 503, text: async () => "down" }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <T3Connect node="node-one" workspace="demo" enabled={false} />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Enable T3 Connect" }));
  fireEvent.click(screen.getByRole("button", { name: "Request approval" }));
  expect(await screen.findByText(/No approval was granted/)).toBeVisible();
});

it("offers no Approvals link when the request fails", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: false, status: 500, json: async () => ({}) })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <T3Connect node="node-one" workspace="demo" enabled={false} />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Enable T3 Connect" }));
  fireEvent.click(screen.getByRole("button", { name: "Request approval" }));
  expect(await screen.findByText(/No approval was granted/)).toBeVisible();
  expect(screen.queryByRole("link", { name: "Review in Approvals" })).toBeNull();
});
