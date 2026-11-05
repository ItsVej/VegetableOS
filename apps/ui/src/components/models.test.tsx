import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Models } from "./models";
vi.mock("./start-work", () => ({
  ChatGPT: ({ node, routeActive }: { node: string; routeActive?: boolean }) => (
    <>
      <p>Sign in on {node}</p>
      {routeActive && <span>Route active</span>}
    </>
  ),
}));
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("lists hub accounts and models and removes accounts through the owner API", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
            : path.endsWith("/start-work")
              ? { chatgpt: { state: "done" } }
              : path.endsWith("/remove")
                ? { state: "signed-out" }
                : {
                    accounts: [{ provider: "codex", name: "ChatGPT account 1" }],
                    models: ["gpt-6.1-sol"],
                    models_available: true,
                  },
        ),
        { headers: { "Content-Type": "application/json" } },
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("gpt-6.1-sol")).toBeVisible();
  expect(await screen.findByText("Sign in on hub")).toBeVisible();
  expect(await screen.findByText("Route active")).toBeVisible();
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in provider" }));
  await waitFor(() =>
    expect(fetcher.mock.calls.some(([path]) => path === "/owner/nodes/hub/model-login?provider=claude")).toBe(
      true,
    ),
  );
  fireEvent.click(screen.getByRole("button", { name: "Sign out all provider accounts" }));
  await waitFor(() =>
    expect(fetcher.mock.calls.some(([path]) => path === "/owner/models/remove")).toBe(true),
  );
  expect(await screen.findByRole("status")).toHaveTextContent("Signed out");
});
