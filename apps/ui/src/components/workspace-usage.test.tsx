import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { WorkspaceUsage } from "./workspace-usage";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("loads usage only when opened, scopes records and leaves missing token counts unknown", async () => {
  const record = (workspace: string, tokens: number | null) =>
    JSON.stringify({ kind: "usage", payload: { workspace, tokens, request: workspace } });
  const fetcher = vi.fn(async () => ({
    ok: true,
    json: async () => [
      {
        node: "one",
        jsonl: [record("demo", null), record("demo", 7), record("other", 50), "invalid"].join("\n"),
      },
      { node: "two", jsonl: record("demo", 999) },
    ],
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceUsage node="one" workspace="demo" />
    </QueryClientProvider>,
  );
  expect(fetcher).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Show model requests"));
  await waitFor(() => expect(screen.getByText(/1 request has no token count/)).toBeVisible());
  expect(screen.getByText(/Some records could not be read/)).toBeVisible();
  expect(screen.getByText("7")).toBeVisible();
  expect(screen.getByText("2")).toBeVisible();
  expect(screen.queryByText(/999|50/)).toBeNull();
  expect(fetcher.mock.calls).toHaveLength(1);
});
