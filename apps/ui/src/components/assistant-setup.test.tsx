import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { AssistantSetupAction } from "./assistant-setup";
afterEach(() => vi.unstubAllGlobals());
test.each(["not set up", "setting up", "ready", "failed"])(
  "shows %s from the node and polls on Check again",
  async (state) => {
    const fetcher = vi.fn(
      async (url: string) =>
        new Response(
          JSON.stringify(
            url === "/owner/nodes" ? [{ node: "hub" }] : { role: "hub", state, reason: "closed reason" },
          ),
        ),
    );
    vi.stubGlobal("fetch", fetcher);
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <AssistantSetupAction />
      </QueryClientProvider>,
    );
    expect(await screen.findByText(`${state}: closed reason`)).toBeVisible();
    if (state === "ready")
      expect(screen.getByRole("link", { name: "Open Assistant" })).toHaveAttribute("href", "/assistant/");
    else
      expect(screen.getByRole("button", { name: "Set up the Assistant" })).toHaveProperty(
        "disabled",
        state === "setting up",
      );
    const count = fetcher.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    await vi.waitFor(() => expect(fetcher.mock.calls.length).toBeGreaterThan(count));
  },
);
test("setup prepares one operation and sends no assertion or credential", async () => {
  const fetcher = vi.fn(
    async (url: string) =>
      new Response(
        JSON.stringify(
          url === "/owner/nodes" ? [{ node: "hub" }] : { role: "hub", state: "not set up", reason: "" },
        ),
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AssistantSetupAction />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Set up the Assistant" }));
  expect(await screen.findByRole("link", { name: "Approvals" })).toHaveAttribute("href", "/approvals");
  expect(fetcher).toHaveBeenCalledWith(
    "/owner/nodes/hub/assistant-setup",
    expect.objectContaining({ method: "POST" }),
  );
  const post = fetcher.mock.calls.find(
    (call) => (call as unknown as [string, RequestInit])[1]?.method === "POST",
  ) as unknown as [string, RequestInit];
  expect(post[1].body).toBeUndefined();
});
test("uses the closed hub role and offers repair when the credential wait expires", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (url: string) =>
        new Response(
          JSON.stringify(
            url === "/owner/nodes"
              ? [{ node: "worker" }, { node: "hub" }]
              : url.includes("/worker/")
                ? { role: "node", state: "not set up", reason: "different wording" }
                : { role: "hub", state: "failed", reason: "hub credential unavailable; retry" },
          ),
        ),
    ),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AssistantSetupAction />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("failed: hub credential unavailable; retry")).toBeVisible();
  expect(screen.getByRole("button", { name: "Set up the Assistant" })).toBeEnabled();
});

test.each([false, true])("recovery repair permission is %s", async (allowed) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (url: string) =>
        new Response(
          JSON.stringify(
            url === "/owner/nodes"
              ? [{ node: "hub" }]
              : {
                  role: "hub",
                  state: "setting up",
                  reason: "starting/recovering, retrying",
                  repair_allowed: allowed,
                },
          ),
        ),
    ),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AssistantSetupAction />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("button", { name: "Set up the Assistant" })).toHaveProperty(
    "disabled",
    !allowed,
  );
  if (allowed) {
    fireEvent.click(screen.getByRole("button", { name: "Set up the Assistant" }));
    expect(await screen.findByRole("link", { name: "Approvals" })).toBeVisible();
  }
});
