import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MachineRecovery } from "./machine-recovery";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("prepares machine recovery for Approvals without submitting an assertion", async () => {
  const fetcher = vi.fn(async (path: string, options?: RequestInit) => ({
    ok: true,
    json: async () => (options?.method === "POST" ? {} : path.endsWith("paused-tasks") ? ["demo"] : []),
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MachineRecovery node="one" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Prepare thaw" }));
  await screen.findByRole("link", { name: "Review in Approvals" });
  fireEvent.click(await screen.findByRole("button", { name: "Prepare clear pause for demo" }));
  await waitFor(() => expect(fetcher.mock.calls.filter(([, o]) => o?.method === "POST")).toHaveLength(2));
  expect(fetcher.mock.calls.filter(([, o]) => o?.method === "POST").map(([path]) => path)).toEqual([
    "/owner/nodes/one/thaw",
    "/owner/nodes/one/tasks/demo/clear-pause",
  ]);
  for (const [, options] of fetcher.mock.calls)
    expect(String(options?.body ?? "")).not.toContain("assertion");
});
