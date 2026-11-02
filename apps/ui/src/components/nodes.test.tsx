import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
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
  expect(screen.getByText("node-two")).toBeVisible();
});
