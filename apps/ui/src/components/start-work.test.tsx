import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ChatGPT, LoginView, type Setup, StartWork } from "./start-work";

afterEach(cleanup);
const setup: Setup = {
  template: "ubuntu-26.04-v1",
  defaults: { size_gib: 64, vcpu: 4, memory_gib: 8 },
  capacity: { size_gib: 100, vcpu: 8, memory_gib: 16 },
  workspaces: [],
  chatgpt: { state: "not started", reason: "Sign in on the hub" },
  t3: { state: "unavailable", reason: "Create a workspace first" },
};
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
        <StartWork machine={{ node: "hub", name: "Hub" }} open />
      </QueryClientProvider>,
    );
    await screen.findByLabelText("Workspace name");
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
    renderChatGPT();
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
        <StartWork machine={{ node: "aubergine", name: "Aubergine" }} open />
      </QueryClientProvider>,
    );
    await screen.findByLabelText("Workspace name");
    expect(await screen.findByRole("status")).toHaveTextContent(/being installed/);
    expect(screen.getByRole("button", { name: "Create workspace" })).toBeDisabled();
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
    renderChatGPT({ updateRequired: true });
    fireEvent.click(screen.getByRole("button", { name: "Update ChatGPT" }));
    expect(await screen.findByText(/Open Approvals to review/)).toBeVisible();
    expect(fetcher.mock.calls.some(([p]) => p.endsWith("/model-route"))).toBe(true);
    expect(fetcher.mock.calls.some(([p]) => p.includes("model-login"))).toBe(false);
    expect(screen.getByRole("button", { name: "Sign in again" })).toBeVisible();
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
        <StartWork machine={{ node: "hub", name: "Hub" }} open />
      </QueryClientProvider>,
    );
    await screen.findByLabelText("Workspace name");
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
        <StartWork machine={{ node: "hub", name: "Hub" }} open />
      </QueryClientProvider>,
    );
    await screen.findByLabelText("Workspace name");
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

// The machine names the reservation beside its own name; see e2e/attention.e2e.ts.
it("does not offer the whole machine while an interrupted reservation holds it", async () => {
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
      <StartWork machine={{ node: "hub", name: "Hub" }} open />
    </QueryClientProvider>,
  );
  await screen.findByLabelText("Workspace name");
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
        <StartWork machine={{ node: "hub", name: "Hub" }} open />
      </QueryClientProvider>,
    );
    await screen.findByLabelText("Workspace name");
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
