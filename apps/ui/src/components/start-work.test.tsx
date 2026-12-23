import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ChatGPT, Checklist, LoginView, type Setup, setupProgress, StartWork } from "./start-work";

afterEach(cleanup);
const setup: Setup = {
  template: "ubuntu-26.04-v1",
  defaults: { size_gib: 64, vcpu: 4, memory_gib: 8 },
  capacity: { size_gib: 100, vcpu: 8, memory_gib: 16 },
  workspaces: [],
  chatgpt: { state: "not started", reason: "Sign in on the hub" },
  t3: { state: "unavailable", reason: "Create a workspace first" },
};
it("shows each state with its reason and an explicit action", () => {
  const action = vi.fn();
  render(<Checklist data={setup} action={action} />);
  expect(screen.getAllByText("Optional")).toHaveLength(1);
  expect(screen.getByText("Needs setup")).toBeVisible();
  expect(screen.getByRole("button", { name: "Create workspace" })).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Create workspace" }));
  expect(action).toHaveBeenCalledWith("New workspace");
});
it("collapses on the critical path even when optional connections are unavailable", () => {
  const done: Setup = {
    ...setup,
    chatgpt: { state: "done", reason: "" },
    t3: { state: "in progress", reason: "" },
    workspaces: [{ name: "demo", state: "Running" }],
  };
  const action = vi.fn();
  render(<Checklist data={done} action={action} />);
  expect(screen.getByText(/ChatGPT connected/)).toBeVisible();
  expect(screen.getByRole("button", { name: "New workspace" })).toBeVisible();
});
it("does not report a stopped template workspace as completed work", () => {
  render(
    <Checklist
      data={{
        ...setup,
        workspaces: [{ name: "demo", state: "Stopped" }],
      }}
      action={vi.fn()}
    />,
  );
  expect(screen.queryByText(/All set/)).toBeNull();
  expect(screen.queryByText("Running")).toBeNull();
  expect(screen.getByRole("button", { name: "Start workspace" })).toBeEnabled();
});
it.each(["idle", "waiting", "verified", "failed", "expired"] as const)("renders device login %s", (state) => {
  const act = vi.fn();
  render(
    <LoginView
      login={{ state, url: "https://auth.openai.com/codex/device", code: "FIXTURE-CODE", expires_in: 120 }}
      done={false}
      busy={false}
      act={act}
    />,
  );
  if (state === "waiting") {
    expect(screen.getByText("FIXTURE-CODE")).toBeVisible();
    expect(screen.getByRole("timer")).toHaveTextContent(/Code valid for \d:\d\d/);
    fireEvent.click(screen.getByRole("button", { name: "Cancel sign-in" }));
    expect(act).toHaveBeenCalledWith("cancel");
  } else if (state === "verified") {
    expect(screen.queryByText("FIXTURE-CODE")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Review ChatGPT settings" }));
    expect(act).toHaveBeenCalledWith("enable");
  } else {
    expect(screen.queryByText("FIXTURE-CODE")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Connect ChatGPT" }));
    expect(act).toHaveBeenCalledWith("start");
  }
});
it("has one primary next action and collapses completed descriptions", () => {
  render(
    <Checklist data={{ ...setup, chatgpt: { state: "done", reason: "hidden detail" } }} action={vi.fn()} />,
  );
  expect(document.querySelectorAll(".setup-primary")).toHaveLength(1);
  expect(screen.queryByText("hidden detail")).toBeNull();
});
it("reports configured and active honestly", () => {
  render(<LoginView login={{ state: "verified" }} done busy={false} act={vi.fn()} />);
  expect(screen.getByText(/does not check whether your subscription is active/)).toBeVisible();
  expect(screen.queryByRole("button")).toBeNull();
});

it("puts the controlled panel in its row and labels a running task honestly", () => {
  const { container } = render(
    <Checklist
      data={{
        ...setup,
        workspaces: [{ name: "demo", state: "Running" }],
      }}
      action={vi.fn()}
      active="Connect ChatGPT"
      panel={<p>Panel content</p>}
    />,
  );
  // The open step's own button becomes its secondary Close toggle.
  const button = screen.getByRole("button", { name: "Close Connect ChatGPT" });
  expect(button).toHaveTextContent("Close");
  expect(button).not.toHaveClass("setup-primary");
  expect(button).toHaveAttribute("aria-expanded", "true");
  expect(button.closest("li")).toContainElement(screen.getByText("Panel content"));
  expect(container.querySelector(`#${button.getAttribute("aria-controls")}`)).toBeVisible();
  expect(screen.getByText("Running")).toBeVisible();
});

it("closes the open step from its own toggle and shows why a step is unavailable", () => {
  const onClose = vi.fn();
  const action = vi.fn();
  render(
    <Checklist
      data={{ ...setup, chatgpt: { state: "unavailable", reason: "An older ChatGPT setup was found." } }}
      action={action}
      onClose={onClose}
      active="Connect ChatGPT"
      panel={<p>Panel content</p>}
    />,
  );
  expect(screen.getByText("An older ChatGPT setup was found.")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Close Connect ChatGPT" }));
  expect(onClose).toHaveBeenCalledOnce();
  expect(action).not.toHaveBeenCalled();
});

it("shows the node workspace refusal before ChatGPT is configured", async () => {
  const message = "A workspace with this name already exists. Choose another name.";
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, options?: RequestInit) => {
      if (options?.method === "POST") return new Response(message, { status: 409 });
      return new Response(
        JSON.stringify(path === "/owner/nodes" ? [{ node: "hub", name: "Hub", state: "Ready" }] : setup),
      );
    }),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Create workspace" }));
    expect(screen.getByText(/You can create it before connecting ChatGPT/)).toBeVisible();
    fireEvent.change(screen.getByLabelText("Workspace name"), { target: { value: "demo" } });
    fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
    expect(await screen.findByText(message)).toBeVisible();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("turns on an existing sign-in without starting device login", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", state: "Ready" }]
            : path === "/owner/approvals"
              ? []
              : {
                  ...setup,
                  chatgpt: { state: "in progress", reason: "Signed in. Turn it on with your passkey." },
                },
        ),
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Turn on ChatGPT" }));
    fireEvent.click(screen.getByRole("button", { name: "Turn on ChatGPT" }));
    expect(await screen.findByText(/Open Approvals to review/)).toBeVisible();
    expect(fetcher.mock.calls.some(([p]) => p.endsWith("/model-route"))).toBe(true);
    expect(fetcher.mock.calls.some(([p]) => p.includes("model-login"))).toBe(false);
    expect(screen.getByRole("button", { name: "Sign in again" })).toBeVisible();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("disables creation while the template installs", async () => {
  const reason =
    "New workspaces need the template. The workspace template is being installed on this machine.";
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) =>
      Response.json(
        path === "/owner/nodes"
          ? [{ node: "aubergine", name: "Aubergine", state: "Ready" }]
          : path === "/owner/approvals"
            ? []
            : { ...setup, workspace_status: { state: "in progress", reason } },
      ),
    ),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Create workspace" }));
    expect(await screen.findByRole("status")).toHaveTextContent(/being installed/);
    expect(screen.getByRole("button", { name: "Create workspace" })).toBeDisabled();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("summarizes signed-in ChatGPT and reports missing template honestly", () => {
  const data: Setup = {
    ...setup,
    chatgpt: { state: "in progress", reason: "Waiting for your approval" },
    workspace_status: {
      state: "unavailable",
      reason: "The workspace template is not installed on this machine yet.",
    },
  };
  expect(setupProgress(data).next).toBe("turn on ChatGPT");
  render(<Checklist data={data} action={vi.fn()} />);
  expect(screen.getByText(data.workspace_status!.reason)).toBeVisible();
  expect(screen.getByText("Waiting for your approval")).toBeVisible();
});

it("links a pending model route on the selected node to Approvals", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", state: "Ready" }]
            : path === "/owner/approvals"
              ? [{ node: "hub", canonical: { operation: { kind: "model-route" } } }]
              : { ...setup, chatgpt: { state: "in progress", reason: "Signed in" } },
        ),
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Turn on ChatGPT" }));
    expect(await screen.findByRole("link", { name: "Review in Approvals" })).toHaveAttribute(
      "href",
      "/approvals",
    );
    expect(fetcher.mock.calls.some(([p]) => p.includes("model-login"))).toBe(false);
    expect(fetcher.mock.calls.some(([p]) => p.endsWith("model-route"))).toBe(false);
  } finally {
    vi.unstubAllGlobals();
  }
});

function renderChatGPT(props: Partial<React.ComponentProps<typeof ChatGPT>> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = (extra = props) => (
    <QueryClientProvider client={client}>
      <ChatGPT node="hub" done={false} signedIn autoStart {...extra} />
    </QueryClientProvider>
  );
  return { ...render(view()), view };
}
it.each(["idle", "verified"])(
  "starts exactly one login from %s when signing in again and preserves focus",
  async (state) => {
    const fetcher = vi.fn(
      async (_path: string, options?: RequestInit) =>
        new Response(
          JSON.stringify(
            options?.method === "POST"
              ? {
                  state: "waiting",
                  code: "NEW-CODE",
                  url: "https://auth.openai.com/codex/device",
                  expires_in: 120,
                }
              : { state },
          ),
        ),
    );
    vi.stubGlobal("fetch", fetcher);
    try {
      renderChatGPT();
      const button = screen.getByRole("button", { name: "Sign in again" });
      button.focus();
      fireEvent.click(button);
      expect(await screen.findByText("NEW-CODE")).toBeVisible();
      expect(fetcher.mock.calls.filter(([, options]) => options?.method === "POST")).toHaveLength(1);
      expect(screen.getByText("Sign in to ChatGPT to continue.").closest("[role=status]")).toHaveFocus();
    } finally {
      vi.unstubAllGlobals();
    }
  },
);
it("shows done before signed-in and never prepares another approval", async () => {
  const fetcher = vi.fn();
  vi.stubGlobal("fetch", fetcher);
  try {
    const { rerender, view } = renderChatGPT();
    rerender(view({ done: true, signedIn: true }));
    expect(screen.getByText(/does not check whether your subscription is active/)).toBeVisible();
    expect(screen.queryByRole("button")).toBeNull();
    await act(async () => {});
    expect(fetcher).not.toHaveBeenCalled();
  } finally {
    vi.unstubAllGlobals();
  }
});
it("focuses the status and shows a single approvals link after turn-on", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response("{}")),
  );
  try {
    renderChatGPT();
    const button = screen.getByRole("button", { name: "Turn on ChatGPT" });
    button.focus();
    fireEvent.click(button);
    await screen.findByRole("link", { name: "Review in Approvals" });
    expect(screen.getAllByRole("link")).toHaveLength(1);
    expect(screen.getByRole("status")).toHaveTextContent("Waiting for your approval");
    await waitFor(() => expect(screen.getByRole("status")).toHaveFocus());
  } finally {
    vi.unstubAllGlobals();
  }
});
it("asks for sign-in again when the ready marker is stale", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response("model store validation failed", { status: 409 })),
  );
  try {
    renderChatGPT();
    fireEvent.click(screen.getByRole("button", { name: "Turn on ChatGPT" }));
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Sign in again and try again"));
    expect(screen.queryByText(/Check your owner session/)).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

it.each([401, 403, 500, "network"])("explains model-route failure %s", async (status) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => {
      if (status === "network") throw new TypeError("network unavailable");
      return new Response("untrusted details", { status: status as number });
    }),
  );
  try {
    renderChatGPT();
    fireEvent.click(screen.getByRole("button", { name: "Turn on ChatGPT" }));
    const message =
      status === 401 || status === 403
        ? "ChatGPT could not be turned on. Check your owner session and try again."
        : "ChatGPT could not be turned on. Try again.";
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent(message));
    expect(screen.queryByText(/Sign in again and try again/)).toBeNull();
    expect(screen.queryByText(/untrusted details/)).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("keeps an open ChatGPT panel visible when the server reports done", async () => {
  const client = new QueryClient();
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (path: string) =>
        new Response(
          JSON.stringify(
            path === "/owner/nodes"
              ? [{ node: "hub", name: "Hub", state: "Ready" }]
              : path === "/owner/approvals"
                ? []
                : { ...setup, chatgpt: { state: "in progress", reason: "Signed in" } },
          ),
        ),
    ),
  );
  try {
    render(
      <QueryClientProvider client={client}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Turn on ChatGPT" }));
    await act(async () => {
      client.setQueryData(["start-work", "hub"], {
        ...setup,
        chatgpt: { state: "done", reason: "Connected" },
      });
    });
    expect(await screen.findByText(/does not check whether your subscription is active/)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Turn on ChatGPT" })).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

it.each([false, true])(
  "keeps the approval handoff through repeated polls (already signed in: %s)",
  async (signedIn) => {
    let polls = 0;
    const fetcher = vi.fn(async (path: string, init?: RequestInit) => {
      if (path.endsWith("model-login") && (!init?.method || init.method === "GET")) polls += 1;
      return Response.json(path.endsWith("model-login") ? { state: "verified" } : {});
    });
    vi.stubGlobal("fetch", fetcher);
    try {
      renderChatGPT({ signedIn, autoStart: false });
      if (signedIn) fireEvent.click(screen.getByRole("button", { name: "Sign in again" }));
      fireEvent.click(await screen.findByRole("button", { name: "Review ChatGPT settings" }));
      expect(await screen.findByRole("link", { name: "Review in Approvals" })).toBeVisible();
      const previousPolls = polls;
      await waitFor(() => expect(polls).toBeGreaterThan(previousPolls + 1), { timeout: 5500 });
      expect(screen.getByRole("link", { name: "Review in Approvals" })).toBeVisible();
      expect(fetcher.mock.calls.filter(([path]) => path.endsWith("model-route"))).toHaveLength(1);
      expect(screen.getAllByRole("link")).toHaveLength(1);
      expect(screen.getByRole("status")).toHaveFocus();
    } finally {
      vi.unstubAllGlobals();
    }
  },
);

it("shows a template note separately from a completed workspace step", () => {
  render(
    <Checklist
      data={{
        ...setup,
        workspaces: [{ name: "demo", state: "Stopped" }],
        workspace_status: { state: "done", reason: "New workspaces need the template." },
      }}
      action={vi.fn()}
    />,
  );
  const note = screen.getByText("New workspaces need the template.");
  expect(note).toBeVisible();
  expect(note.closest("li")).toHaveClass("setup-done");
});

it("keeps setup steps visible when workspace listing is unavailable", () => {
  render(
    <Checklist
      data={{
        ...setup,
        workspaces: null,
        workspace_listing: "unavailable",
        workspace_status: {
          state: "unavailable",
          reason: "Workspace storage is unavailable. Provision or repair it in machine settings.",
        },
      }}
      action={vi.fn()}
    />,
  );
  expect(screen.getByText(/Provision or repair/)).toBeVisible();
  expect(screen.queryByText(/GitHub/)).toBeNull();
  expect(screen.getByRole("button", { name: "Connect ChatGPT" })).toBeVisible();
  expect(screen.getByText("Create a workspace first")).toBeVisible();
});

it("updates a stale route through approval without starting device login", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", state: "Ready" }]
            : path === "/owner/approvals"
              ? []
              : {
                  ...setup,
                  chatgpt: {
                    state: "in progress",
                    update_required: true,
                    reason: "Update the ChatGPT route to gpt-6.1-sol with your passkey.",
                  },
                },
        ),
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Update ChatGPT" }));
    fireEvent.click(screen.getByRole("button", { name: "Update ChatGPT" }));
    expect(await screen.findByText(/Open Approvals to review/)).toBeVisible();
    expect(fetcher.mock.calls.some(([p]) => p.endsWith("/model-route"))).toBe(true);
    expect(fetcher.mock.calls.some(([p]) => p.includes("model-login"))).toBe(false);
    expect(screen.getByRole("button", { name: "Sign in again" })).toBeVisible();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("offers to start a stopped workspace before connecting T3 Code", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "one", name: "Carrot", state: "Ready" }]
          : url.endsWith("/start-work")
            ? {
                ...setup,
                t3: { state: "in progress", reason: "Ready to connect" },
                workspaces: [{ name: "demo", state: "Stopped" }],
              }
            : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <StartWork />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Open in T3 Code" }));
  const list = await screen.findByRole("list", { name: "Workspaces for T3 Code" });
  expect(list).toHaveTextContent("demo: Stopped");
  expect(list).toHaveTextContent("Start it before connecting with T3 Code.");
  expect(screen.getByRole("button", { name: "Start workspace demo" })).toBeEnabled();
  vi.unstubAllGlobals();
});

it("links and starts Windows from the T3 setup step on a Windows-only machine", async () => {
  const fetcher = vi.fn(async (url: string) => ({
    ok: true,
    json: async () =>
      url === "/owner/nodes"
        ? [{ node: "one", name: "Carrot", state: "Ready" }]
        : url.endsWith("/start-work")
          ? { ...setup, windows_pilots: [{ name: "win-demo", state: "Stopped" }] }
          : {},
  }));
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Open in T3 Code" }));
    expect(await screen.findByRole("link", { name: "Set up T3 Code on win-demo" })).toHaveAttribute(
      "href",
      "/workspaces/one/win-demo/setup?kind=windows#connect",
    );
    fireEvent.click(screen.getByRole("button", { name: "Start workspace win-demo" }));
    await waitFor(() =>
      expect(fetcher).toHaveBeenCalledWith(
        "/owner/nodes/one/workspaces/win-demo/start?kind=windows",
        expect.objectContaining({ method: "POST" }),
      ),
    );
  } finally {
    vi.unstubAllGlobals();
  }
});
it("lists every workspace in the T3 step, not only the first", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "one", name: "Carrot", state: "Ready" }]
          : url.endsWith("/start-work")
            ? {
                ...setup,
                t3: { state: "in progress", reason: "Ready to connect" },
                workspaces: [
                  { name: "alpha", state: "Running" },
                  { name: "beta", state: "Stopped" },
                ],
              }
            : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <StartWork />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Open in T3 Code" }));
  const list = await screen.findByRole("list", { name: "Workspaces for T3 Code" });
  expect(list).toHaveTextContent("alpha: Running");
  expect(list).toHaveTextContent("beta: Stopped");
  expect(screen.getByRole("button", { name: "Stop workspace alpha" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Start workspace beta" })).toBeEnabled();
  vi.unstubAllGlobals();
});

it("clarifies external client connection and provides SSH copy tools", async () => {
  const customSetup: Setup = {
    ...setup,
    workspaces: [{ name: "demo", state: "Running" }],
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path === "/owner/nodes")
        return new Response(JSON.stringify([{ node: "hub", name: "Hub", state: "Ready" }]));
      if (path === "/owner/approvals") return new Response(JSON.stringify([]));
      return new Response(JSON.stringify(customSetup));
    }),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Open in T3 Code" }));
    expect(screen.getByText("Sign in to T3")).toBeVisible();
    fireEvent.click(screen.getByText("Connect over SSH instead"));
    expect(screen.getByRole("button", { name: "Copy command" })).toBeVisible();
    expect(screen.getByText(/veg workspace ssh-config demo --write/)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Copy SSH config snippet" })).toBeNull();
    expect(screen.queryByText(/ssh-proxy|accept-new/)).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("discloses supported desktop client requirement before task investment and links official docs", async () => {
  const customSetup: Setup = {
    ...setup,
    workspaces: [{ name: "demo", state: "Running" }],
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path === "/owner/nodes")
        return new Response(JSON.stringify([{ node: "hub", name: "Hub", state: "Ready" }]));
      if (path === "/owner/approvals") return new Response(JSON.stringify([]));
      return new Response(JSON.stringify(customSetup));
    }),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        \n <StartWork />
      </QueryClientProvider>,
    );

    // Notice at checklist level
    expect(await screen.findByText("Connect with T3 Code")).toBeVisible();
    expect(screen.getByText(/On phones: Create workspaces/i)).toBeVisible();

    // Open T3 Code step and inspect official links
    fireEvent.click(await screen.findByRole("button", { name: "Open in T3 Code" }));
    fireEvent.click(screen.getByText("Connect over SSH instead"));
    fireEvent.click(screen.getByText("Security and troubleshooting"));
    expect(screen.getByText("T3 Code documentation")).toBeVisible();
    expect(screen.getByRole("link", { name: "T3 Code Install Guide" })).toHaveAttribute(
      "href",
      "https://github.com/pingdotgg/t3code/blob/main/docs/user/install.md",
    );
    expect(screen.getByRole("link", { name: "T3 Code Remote Access Guide" })).toHaveAttribute(
      "href",
      "https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md",
    );
    expect(screen.getByRole("link", { name: "T3 Code Release v0.1.11" })).toHaveAttribute(
      "href",
      "https://github.com/pingdotgg/t3code/releases/tag/v0.1.11",
    );
  } finally {
    vi.unstubAllGlobals();
  }
});

it("keeps account sign-in available without offering redundant route enablement", () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ChatGPT node="hub" done={false} signedIn routeActive />
    </QueryClientProvider>,
  );
  expect(screen.queryByRole("button", { name: "Turn on ChatGPT" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Sign in again" })).toBeVisible();
  expect(screen.getByText("Signed in. Model route is on.")).toBeVisible();
});

it.each([true, false])("creates with T3 Connect %s bound into the request", async (enabled) => {
  const fetcher = vi.fn(async (path: string, options?: RequestInit) => {
    if (options?.method === "POST") return new Response(JSON.stringify({}));
    return new Response(
      JSON.stringify(path === "/owner/nodes" ? [{ node: "hub", name: "Hub", state: "Ready" }] : setup),
    );
  });
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Create workspace" }));
    const checkbox = screen.getByRole("checkbox", { name: "Allow T3 Connect (recommended)" });
    expect(checkbox).toBeChecked();
    if (!enabled) fireEvent.click(checkbox);
    fireEvent.change(screen.getByLabelText("Workspace name"), { target: { value: "demo" } });
    fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
    await waitFor(() => expect(fetcher.mock.calls.some(([, opts]) => opts?.method === "POST")).toBe(true));
    const post = fetcher.mock.calls.find(([, opts]) => opts?.method === "POST")!;
    expect(JSON.parse(post[1]!.body as string)).toMatchObject({ name: "demo", t3_connect: enabled });
    // A direct owner-session create (no pending operation) links straight to the new workspace.
    expect(await screen.findByRole("link", { name: "Open demo" })).toHaveAttribute(
      "href",
      "/workspaces/hub/demo/setup",
    );
  } finally {
    vi.unstubAllGlobals();
  }
});

it("creates and starts Windows through its node's private template", async () => {
  let finishStart!: () => void;
  const pendingStart = new Promise<void>((resolve) => {
    finishStart = resolve;
  });
  let started = false;
  const fetcher = vi.fn(async (path: string, options?: RequestInit) => {
    if (path.endsWith("/start?kind=windows")) {
      await pendingStart;
      started = true;
      return new Response("{}");
    }
    if (options?.method === "POST") return new Response(JSON.stringify({ workspace: "win-demo" }));
    if (path === "/owner/nodes" || path === "/owner/approvals") return new Response("[]");
    return new Response(
      JSON.stringify({
        ...setup,
        windows_template: {
          id: "windows-11-pro",
          system_disk_gib: 72,
          unattended: true,
          license_review: true,
        },
        windows_pilots: [{ name: "win-demo", state: started ? "Running" : "Stopped" }],
      }),
    );
  });
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork machine={{ node: "aubergine", name: "Aubergine" }} open />
      </QueryClientProvider>,
    );
    fireEvent.change(await screen.findByLabelText("Operating system"), { target: { value: "windows" } });
    expect(screen.queryByText("Allow T3 Connect (recommended)")).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Workspace name"), { target: { value: "demo" } });
    fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
    expect(fetcher.mock.calls.some(([, opts]) => opts?.method === "POST")).toBe(false);
    fireEvent.click(screen.getByRole("checkbox", { name: /I accept the Windows/ }));
    fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
    const start = await screen.findByRole("button", { name: "Start workspace win-demo" });
    expect(screen.getByRole("link", { name: "Open win-demo" })).toHaveAttribute(
      "href",
      "/workspaces/aubergine/win-demo/setup?kind=windows",
    );
    const create = fetcher.mock.calls.find(([, opts]) => opts?.method === "POST");
    expect(create?.[0]).toBe("/owner/nodes/aubergine/workspaces");
    expect(JSON.parse(String(create?.[1]?.body))).toMatchObject({
      template: "windows-11-pro",
      name: "demo",
      size_gib: 28,
      t3_connect: false,
      windows_license_reviewed: true,
      whole_machine: false,
    });
    fireEvent.click(start);
    expect(screen.getByRole("button", { name: "Starting workspace win-demo" })).toBeDisabled();
    expect(screen.queryByText(/stays off/)).not.toBeInTheDocument();
    finishStart();
    expect(await screen.findByText("Workspace win-demo started.")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Start workspace win-demo" })).not.toBeInTheDocument();
    expect(fetcher).toHaveBeenCalledWith(
      "/owner/nodes/aubergine/workspaces/win-demo/start?kind=windows",
      expect.objectContaining({ method: "POST" }),
    );
  } finally {
    vi.unstubAllGlobals();
  }
});

it.each([true, false])("offers whole machine only on an empty machine: %s", async (empty) => {
  const fetcher = vi.fn(
    async (path: string, options?: RequestInit) =>
      new Response(
        JSON.stringify(
          options?.method === "POST"
            ? {}
            : path === "/owner/nodes"
              ? [{ node: "hub", name: "Hub", state: "Ready" }]
              : {
                  ...setup,
                  whole_machine_available: empty,
                  resource_availability: {
                    size_gib: 180,
                    vcpu: 6,
                    memory_gib: 27,
                    host_vcpu: 2,
                    host_memory_gib: 5,
                    total_vcpu: 8,
                    total_memory_gib: 32,
                  },
                  workspaces: empty ? [] : [{ name: "existing", state: "Stopped" }],
                },
        ),
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Create workspace" }));
    const option = screen.queryByRole("radio", { name: /Whole machine/ });
    if (empty) {
      // Whole machine is the default on an empty machine.
      expect(option).toBeChecked();
      expect(screen.getByLabelText("CPU (vCPU)")).toBeDisabled();
      expect(screen.getByRole("meter", { name: "CPU allocation" })).toHaveAttribute("value", "6");
      expect(screen.getByRole("meter", { name: "Memory allocation" })).toHaveAttribute("max", "27");
      fireEvent.click(screen.getByRole("radio", { name: /Custom size/ }));
      fireEvent.change(screen.getByLabelText("CPU (vCPU)"), { target: { value: "3" } });
      expect(screen.getByRole("meter", { name: "CPU allocation" })).toHaveAttribute("value", "3");
      expect(screen.getByText("3 vCPU left after allocation")).toBeVisible();
      fireEvent.click(option!);
      expect(screen.getByLabelText("Memory (GiB)")).toBeDisabled();
      expect(screen.getByLabelText("Workspace disk (GiB)")).toBeDisabled();
      fireEvent.change(screen.getByLabelText("Workspace name"), { target: { value: "demo" } });
      fireEvent.submit(screen.getByLabelText("Workspace name").closest("form")!);
      await waitFor(() => expect(fetcher.mock.calls.some(([, opts]) => opts?.method === "POST")).toBe(true));
      expect(
        JSON.parse(fetcher.mock.calls.find(([, opts]) => opts?.method === "POST")![1]!.body as string)
          .whole_machine,
      ).toBe(true);
    } else {
      expect(option).toBeDisabled();
      expect(screen.getByRole("radio", { name: /Custom size/ })).toBeChecked();
    }
  } finally {
    vi.unstubAllGlobals();
  }
});

it("names an interrupted whole-machine reservation and hides the option", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (path: string) =>
        new Response(
          JSON.stringify(
            path === "/owner/nodes"
              ? [{ node: "hub", name: "Hub", state: "Ready" }]
              : { ...setup, whole_machine: "partial", whole_machine_available: false, workspaces: [] },
          ),
        ),
    ),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <StartWork />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Workspace partial takes this whole machine/)).toBeVisible();
  fireEvent.click(await screen.findByRole("button", { name: "Create workspace" }));
  expect(screen.queryByRole("radio", { name: /Whole machine/ })).toBeDisabled();
});

it("preserves the device code and cancel action through a transient poll failure", async () => {
  let fail = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async () =>
      fail
        ? new Response("unavailable", { status: 503 })
        : Response.json({
            state: "waiting",
            code: "TEST-CODE",
            url: "https://auth.openai.com/codex/device",
            expires_at: Math.floor(Date.now() / 1000) + 900,
          }),
    ),
  );
  try {
    renderChatGPT({ signedIn: false, autoStart: false });
    expect(await screen.findByText("TEST-CODE")).toBeVisible();
    fail = true;
    await waitFor(() => expect(screen.getByText(/Sign-in status could not be refreshed/)).toBeVisible(), {
      timeout: 3500,
    });
    expect(screen.getByText("TEST-CODE")).toBeVisible();
    expect(screen.getByRole("button", { name: "Cancel sign-in" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Connect ChatGPT" })).not.toBeInTheDocument();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("uses state-neutral recovery text before a sign-in has started", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response("unavailable", { status: 503 })),
  );
  try {
    renderChatGPT({ signedIn: false, autoStart: false });
    expect(await screen.findByText(/If this continues, check your owner session/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Connect ChatGPT" })).toBeEnabled();
    expect(screen.queryByText(/use the code or cancel/)).not.toBeInTheDocument();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("does not adopt another provider's terminal verification as Codex", async () => {
  const onVerified = vi.fn();
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json({ state: "verified" })),
  );
  try {
    renderChatGPT({ signedIn: false, autoStart: false, requireCodexLogin: true, onVerified });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 25));
    });
    expect(screen.getByRole("button", { name: "Connect ChatGPT" })).toBeVisible();
    expect(screen.queryByRole("button", { name: "Review ChatGPT settings" })).not.toBeInTheDocument();
    expect(onVerified).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Connect ChatGPT" }));
    expect(await screen.findByRole("button", { name: "Review ChatGPT settings" })).toBeVisible();
    await waitFor(() => expect(onVerified).toHaveBeenCalledTimes(1));
  } finally {
    vi.unstubAllGlobals();
  }
});

it("labels a resumed foreign provider login neutrally and keeps cancellation available", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json({ state: "waiting", provider: "claude", callback: true })),
  );
  try {
    renderChatGPT({ signedIn: false, autoStart: false, requireCodexLogin: true });
    expect(await screen.findByText(/Another provider sign-in is in progress/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Cancel sign-in" })).toBeEnabled();
    expect(screen.queryByText("Requesting your sign-in code…")).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /Open ChatGPT/ })).not.toBeInTheDocument();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("warns about a failed availability refresh and recovers without losing the name", async () => {
  let unavailable = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      if (path.endsWith("/start-work") && unavailable) return new Response("offline", { status: 503 });
      return new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "hub", name: "Hub", state: "Ready" }]
            : path === "/owner/approvals"
              ? []
              : setup,
        ),
      );
    }),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Create workspace" }));
    fireEvent.change(screen.getByLabelText("Workspace name"), { target: { value: "demo" } });
    unavailable = true;
    fireEvent.click(screen.getByRole("button", { name: "Refresh availability" }));
    expect(await screen.findByText(/Could not refresh availability/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Create workspace" })).toBeDisabled();
    unavailable = false;
    fireEvent.click(screen.getByRole("button", { name: "Refresh availability" }));
    await waitFor(() => expect(screen.queryByText(/Could not refresh availability/)).not.toBeInTheDocument());
    expect(screen.getByLabelText("Workspace name")).toHaveValue("demo");
    expect(screen.getByRole("button", { name: "Create workspace" })).toBeEnabled();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("never starts provider login or a route approval on a hub-managed node", async () => {
  const fetcher = vi.fn(
    async (path: string) =>
      new Response(
        JSON.stringify(
          path === "/owner/nodes"
            ? [{ node: "node-a", name: "Second machine", state: "Ready" }]
            : path === "/owner/approvals"
              ? []
              : {
                  ...setup,
                  chatgpt: {
                    state: "unavailable",
                    reason: "The hub model relay is not running.",
                    managed_by_hub: true,
                  },
                },
        ),
      ),
  );
  vi.stubGlobal("fetch", fetcher);
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <StartWork />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Connect ChatGPT" }));
    expect(await screen.findByText(/No sign-in is needed on this machine/)).toBeVisible();
    expect(fetcher.mock.calls.some(([path]) => /model-login|model-route/.test(path))).toBe(false);
  } finally {
    vi.unstubAllGlobals();
  }
});
