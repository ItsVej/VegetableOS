import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { api } from "@/lib/api";
import { Models } from "./models";

const panel = vi.hoisted(() => ({ real: false }));
vi.mock("./start-work", async (original) => {
  const { ChatGPT } = await original<typeof import("./start-work")>();
  return {
    ChatGPT: (props: Parameters<typeof ChatGPT>[0]) =>
      panel.real ? (
        <ChatGPT {...props} />
      ) : (
        <>
          <p>Sign in on {props.node}</p>
          <p>{props.signedIn ? "Codex connected" : "Codex disconnected"}</p>
          {props.routeActive && <span>Route active</span>}
        </>
      ),
  };
});
afterEach(() => {
  cleanup();
  panel.real = false;
  vi.unstubAllGlobals();
});
/** The shell keeps the list of requests that wait for the owner; Models only reads it. */
function Shell() {
  useQuery({ queryKey: ["approvals"], queryFn: api.queue });
  return <Models />;
}
it("lists hub accounts and models and removes accounts through the owner API", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
            : path.endsWith("/start-work")
              ? {
                  chatgpt: { state: "done" },
                  workspaces: [
                    {
                      name: "demo",
                      claude_delivery: "ready",
                      grok_delivery: "unavailable",
                      muse_delivery: "unavailable",
                    },
                  ],
                }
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
  expect(await screen.findByText("Claude Code: Ready")).toBeVisible();
  expect(await screen.findByText("Grok: Unavailable")).toBeVisible();
  expect(await screen.findByText("Muse Code: Unavailable")).toBeVisible();
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in to Claude" }));
  await waitFor(() =>
    expect(fetcher.mock.calls.some(([path]) => path === "/owner/nodes/hub/model-login?provider=claude")).toBe(
      true,
    ),
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Sign out all provider accounts" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Sign out all provider accounts" }));
  await waitFor(() =>
    expect(fetcher.mock.calls.some(([path]) => path === "/owner/models/remove")).toBe(true),
  );
  expect(await screen.findByRole("status")).toHaveTextContent("Signed out");
});

it("does not treat a Claude account as ChatGPT and locks provider selection during login", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (path: string) =>
        new Response(
          JSON.stringify(
            path === "/owner/nodes"
              ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
              : path.endsWith("/start-work")
                ? { chatgpt: { state: "done" } }
                : path.includes("model-login")
                  ? { state: "waiting", code: "TEST" }
                  : {
                      accounts: [{ provider: "claude", name: "Claude account" }],
                      models: [],
                      models_available: true,
                    },
          ),
          { headers: { "Content-Type": "application/json" } },
        ),
    ),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Codex disconnected")).toBeVisible();
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
  expect(screen.queryByText("Codex disconnected")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Sign in to Claude" }));
  expect(await screen.findByText("TEST")).toBeVisible();
  expect(screen.getByLabelText("Provider")).toBeDisabled();
});

it("shows inventory and route failures without claiming a connection state", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) =>
      path === "/owner/models" || path.endsWith("/start-work")
        ? new Response("error", { status: 503 })
        : new Response(JSON.stringify([{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]), {
            headers: { "Content-Type": "application/json" },
          }),
    ),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Model information could not be loaded/)).toBeVisible();
  expect(screen.getByText("Account status is unknown.")).toBeVisible();
  expect(screen.queryByText("Route active")).not.toBeInTheDocument();
  expect(screen.getByText("Model availability is unknown.")).toBeVisible();
});

it("retains a provider callback during a failed inventory refresh", async () => {
  let fail = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path === "/owner/models" && fail) return new Response("error", { status: 503 });
      const value =
        path === "/owner/nodes"
          ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
          : path.endsWith("/start-work")
            ? { chatgpt: { state: "done" } }
            : path.includes("model-login")
              ? { state: "waiting", callback: true }
              : { accounts: [{ provider: "codex", name: "Account" }], models: [], models_available: true };
      return new Response(JSON.stringify(value), { headers: { "Content-Type": "application/json" } });
    }),
  );
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <Models />
    </QueryClientProvider>,
  );
  await screen.findByText("Route active");
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in to Claude" }));
  const input = await screen.findByLabelText("Callback URL");
  fireEvent.change(input, { target: { value: "http://localhost/callback?code=secret" } });
  fail = true;
  await client.refetchQueries({ queryKey: ["models"] });
  expect(await screen.findByText(/current state may be stale/)).toBeVisible();
  expect(screen.getByLabelText("Callback URL")).toHaveValue("http://localhost/callback?code=secret");
  expect(screen.getByLabelText("Provider")).toBeDisabled();
});

it("clears terminal provider state when changing provider", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (path: string) =>
        new Response(
          JSON.stringify(
            path === "/owner/nodes"
              ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
              : path.endsWith("/start-work")
                ? { chatgpt: { state: "done" } }
                : path.includes("model-login")
                  ? { state: "failed" }
                  : { accounts: [], models: [], models_available: true },
          ),
          { headers: { "Content-Type": "application/json" } },
        ),
    ),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  await screen.findByLabelText("Provider");
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in to Claude" }));
  await screen.findByText("Sign-in failed. Start again.");
  fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "kimi" } });
  expect(screen.queryByText("Sign-in failed. Start again.")).not.toBeInTheDocument();
});

it("keeps sign-in available when the first route read fails", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path.endsWith("/start-work")) return new Response("error", { status: 503 });
      return new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
            : { accounts: [], models: [], models_available: false },
        ),
        { headers: { "Content-Type": "application/json" } },
      );
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Sign in on hub")).toBeVisible();
  expect(await screen.findByRole("status")).toHaveTextContent("Model information could not be loaded");
  expect(screen.queryByText("Checking ChatGPT route…")).not.toBeInTheDocument();
  expect(screen.getAllByRole("button", { name: "Try again" })).toHaveLength(1);
});

it("refreshes accounts when a callback verifies immediately", async () => {
  let verified = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path.endsWith("/callback")) {
        verified = true;
        return Response.json({ state: "verified" });
      }
      return Response.json(
        path === "/owner/nodes"
          ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
          : path.endsWith("/start-work")
            ? { chatgpt: { state: "not started" } }
            : path.includes("model-login")
              ? { state: "waiting", callback: true }
              : {
                  accounts: verified ? [{ provider: "claude", name: "New Claude account" }] : [],
                  models: [],
                  models_available: true,
                },
      );
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Provider"), { target: { value: "claude" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in to Claude" }));
  fireEvent.change(await screen.findByLabelText("Callback URL"), {
    target: { value: "http://localhost/callback?code=synthetic" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Complete sign-in" }));
  expect(await screen.findByText("New Claude account")).toBeVisible();
});

it("retains callback submission errors after successful status polling", async () => {
  let polls = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      if (path.endsWith("/callback")) return new Response("unavailable", { status: 503 });
      if (path.includes("model-login") && init?.method === "GET") polls += 1;
      return Response.json(
        path === "/owner/nodes"
          ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
          : path.endsWith("/start-work")
            ? { chatgpt: { state: "not started" } }
            : path.includes("model-login")
              ? { state: "waiting", callback: true }
              : { accounts: [], models: [], models_available: true },
      );
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Models />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByLabelText("Provider"), { target: { value: "claude" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in to Claude" }));
  fireEvent.change(await screen.findByLabelText("Callback URL"), {
    target: { value: "http://localhost/callback?code=synthetic" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Complete sign-in" }));
  expect(await screen.findByText("Sign-in unavailable. Check the hub and try again.")).toBeVisible();
  await waitFor(() => expect(polls).toBeGreaterThan(0), { timeout: 3000 });
  expect(screen.getByText("Sign-in unavailable. Check the hub and try again.")).toBeVisible();
});
it("configures OpenCode Go through the owner API without putting the key in the URL", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
            : path.endsWith("/start-work")
              ? { chatgpt: { state: "done" } }
              : { accounts: [], models: [], models_available: true },
        ),
        { headers: { "Content-Type": "application/json" } },
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Models />
    </QueryClientProvider>,
  );
  fireEvent.change(await screen.findByRole("combobox"), { target: { value: "opencode-go" } });
  fireEvent.change(screen.getByLabelText("OpenCode API key"), { target: { value: "fixture-key" } });
  fireEvent.click(screen.getByRole("button", { name: "Save OpenCode key" }));
  await waitFor(() => expect(fetcher.mock.calls.some(([path]) => path.endsWith("/model-key"))).toBe(true));
  const [path, options] = (fetcher.mock.calls as unknown as [string, RequestInit][]).find(([path]) =>
    path.endsWith("/model-key"),
  )!;
  expect(path).not.toContain("fixture-key");
  expect(JSON.parse(String(options.body))).toEqual({ provider: "opencode-go", api_key: "fixture-key" });
  expect(screen.getByLabelText("OpenCode API key")).toHaveValue("");
});

it("says a request to turn models on is waiting for exactly as long as one is", async () => {
  const request = {
    node: "hub",
    canonical: {
      digest: "d".repeat(64),
      operation: {
        kind: "model-route",
        node: "hub",
        target: "broker",
        parameters: {},
        id: [1],
        expires: 4102444800,
      },
    },
  };
  let waiting: unknown[] = [];
  const fetcher = vi.fn(async (path: string, options?: RequestInit) => {
    if (options?.method === "POST" && path === "/owner/nodes/hub/model-route") waiting = [request];
    return new Response(
      JSON.stringify(
        path === "/owner/nodes"
          ? [{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]
          : path === "/owner/approvals"
            ? waiting
            : path.endsWith("/start-work")
              ? { chatgpt: { state: "not started" }, workspaces: [] }
              : {
                  accounts: [{ provider: "claude", name: "Claude account 1" }],
                  models: [],
                  models_available: true,
                },
      ),
      { headers: { "Content-Type": "application/json" } },
    );
  });
  vi.stubGlobal("fetch", fetcher);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const again = () => act(() => client.refetchQueries({ queryKey: ["approvals"] }));
  render(
    <QueryClientProvider client={client}>
      <Shell />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Turn on models" }));
  expect(await screen.findByText(/Waiting for your approval/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Turn on models" })).toBeNull();
  // Dismissed, expired or approved elsewhere while models are still off: nothing waits any more.
  waiting = [];
  await again();
  expect(await screen.findByRole("button", { name: "Turn on models" })).toBeEnabled();
  expect(screen.queryByText(/Waiting for your approval/)).toBeNull();
  // Asked from another device: this page offers no second request.
  waiting = [request];
  await again();
  expect(await screen.findByText(/Waiting for your approval/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Turn on models" })).toBeNull();
  // One that ran out is no longer waiting.
  waiting = [{ ...request, expired: true }];
  await again();
  expect(await screen.findByRole("button", { name: "Turn on models" })).toBeEnabled();
  expect(fetcher.mock.calls.filter(([path]) => String(path).endsWith("/model-route"))).toHaveLength(1);
});

it.each([
  ["claude", "Turn on models", "Checking whether models are on…"],
  ["codex", "Turn on ChatGPT", "Signed in. Whether models are on is unknown."],
])(
  "offers no second request while it asks whether an approval turned models on (%s)",
  async (provider, turnOn, unsure) => {
    panel.real = true;
    const request = {
      node: "hub",
      canonical: {
        digest: "d".repeat(64),
        operation: {
          kind: "model-route",
          node: "hub",
          target: "broker",
          parameters: {},
          id: [1],
          expires: 4102444800,
        },
      },
    };
    let waiting: unknown[] = [request];
    let on = false;
    // The hub's answer about the route, held until the test lets it go.
    let held: (() => void) | undefined;
    const json = (body: unknown) =>
      new Response(JSON.stringify(body), { headers: { "Content-Type": "application/json" } });
    const fetcher = vi.fn(async (path: string) => {
      if (path === "/owner/nodes") return json([{ node: "hub", name: "Hub", role: "hub", state: "Ready" }]);
      if (path === "/owner/approvals") return json(waiting);
      if (path.endsWith("/start-work")) {
        if (held) await new Promise<void>((resolve) => (held = resolve));
        return json({ chatgpt: { state: on ? "done" : "not started" }, workspaces: [] });
      }
      return json({
        accounts: [{ provider, name: "Account 1" }],
        models: [],
        models_available: true,
      });
    });
    vi.stubGlobal("fetch", fetcher);
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const again = () => act(() => client.refetchQueries({ queryKey: ["approvals"] }));
    const routes = () => fetcher.mock.calls.filter(([path]) => String(path).endsWith("/start-work")).length;
    render(
      <QueryClientProvider client={client}>
        <Shell />
      </QueryClientProvider>,
    );
    expect(await screen.findByText(/Waiting for your approval/)).toBeVisible();
    expect(screen.queryByRole("button", { name: turnOn })).toBeNull();
    // Approved on another device. The route this page holds is from before: it asks again, and
    // says nothing it does not know while the hub has not answered.
    const asked = routes();
    held = () => {};
    waiting = [];
    on = true;
    await again();
    expect(await screen.findByText(unsure)).toBeVisible();
    expect(routes()).toBe(asked + 1);
    expect(screen.queryByRole("button", { name: turnOn })).toBeNull();
    await act(async () => held?.());
    await waitFor(() => expect(screen.queryByText(unsure)).toBeNull());
    expect(screen.queryByRole("button", { name: turnOn })).toBeNull();
    expect(screen.queryByText(/Models are off/)).toBeNull();
  },
);
