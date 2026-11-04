import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { WorkspacesOverview } from "./workspaces-overview";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("keeps reachable machines visible and gates deletion on the exact workspace name", async () => {
  const fetcher = vi.fn(async (url: string) => {
    if (url.endsWith("/workspace-access") && !url.includes("broken"))
      return { ok: true, json: async () => ({ policy: { pairs: [] }, activity: [] }) };
    if (url.includes("broken")) throw new Error("offline");
    return {
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [
              { node: "one", name: "Carrot", state: "Ready" },
              { node: "broken", name: "Pea", state: "Offline" },
            ]
          : {
              workspaces: [
                {
                  name: "demo",
                  delete_blocked_reason: null,
                  state: "Stopped",
                  size: "64GiB",
                  cpus: "4",
                  memory: "8GiB",
                  template: "ubuntu",
                  created_at: "2026-01-01T00:00:00Z",
                  t3_connect: false,
                  mcp_delivery: "template-refresh-required",
                },
              ],
              templates: {},
            },
    };
  });
  vi.stubGlobal("fetch", fetcher);
  const { container } = render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspacesOverview />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("heading", { name: "demo" })).toBeVisible();
  expect(await screen.findByText(/listing unavailable/)).toHaveAttribute("role", "alert");
  expect(screen.getByText(/Template refresh required: veg-guest/)).toBeVisible();
  expect(screen.getAllByRole("heading", { name: "Workspace access" })).toHaveLength(2);
  expect(container.querySelector("table")).toBeNull();
  expect(screen.getByText("64GiB")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Delete demo" }));
  const approve = screen.getByRole("button", { name: "Prepare permanent deletion" });
  expect(screen.getByRole("textbox", { name: "Type demo to confirm" })).toHaveFocus();
  expect(screen.getByRole("heading", { name: "Carrot", level: 2 })).toBeVisible();
  expect(screen.getByRole("region", { name: "Carrot" })).toBeVisible();
  expect(screen.getByRole("heading", { name: "demo", level: 3 })).toBeVisible();
  expect(approve).toBeDisabled();
  fireEvent.change(screen.getByRole("textbox", { name: "Type demo to confirm" }), {
    target: { value: "DEMO" },
  });
  expect(approve).toBeDisabled();
  expect(screen.getByText(/case-sensitive/)).toBeVisible();
  fireEvent.change(screen.getByRole("textbox", { name: "Type demo to confirm" }), {
    target: { value: "demo" },
  });
  expect(approve).toBeEnabled();
  fireEvent.click(approve);
  expect(await screen.findByText(/Review permanent deletion in Approvals/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Delete demo" })).toHaveFocus();
  expect(fetcher).toHaveBeenCalledWith(
    "/owner/nodes/one/workspace-delete",
    expect.objectContaining({ method: "POST", body: JSON.stringify({ workspace: "demo" }) }),
  );
});
