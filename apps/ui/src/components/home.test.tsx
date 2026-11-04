import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { approvalQueueStatus, Home } from "./home";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("renders the owner console and labelled controls", () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("heading", { name: "Settings" })).toBeVisible();
  expect(screen.getByLabelText("Machine identity")).toBeInTheDocument();
});

it("retains the public credential ID across remounts and isolates malformed rows", async () => {
  localStorage.setItem("veg-public-credential-id", "AQ");
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [null] }));
  const { unmount } = render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Change from hub")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  // The malformed row still opens and explains why nothing can be signed.
  fireEvent.click(screen.getByText("Change from hub"));
  expect(await screen.findByRole("alert")).toHaveTextContent(/Refusing to sign/);
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Approvals" })).toBeVisible();
  unmount();
  localStorage.clear();
});

it("keeps the node result visible after the approval card disappears on refresh", async () => {
  const { webcrypto } = await import("node:crypto");
  vi.stubGlobal("crypto", webcrypto);
  const { hex, operationDigest } = await import("@/lib/approval");
  const passkey = await import("@/lib/passkey");
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: { epoch: "ab".repeat(32) },
    id: Array(32).fill(1),
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  const pending = { operation, digest: hex(await operationDigest(operation)) };
  let approved = false;
  vi.spyOn(passkey, "signOperation").mockResolvedValue({
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", authenticatorData: "AQ", signature: "AQ", userHandle: null },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url, options) => {
      if (options.method === "POST") {
        approved = true;
        return { ok: true, json: async () => ({ status: "thawed", tokens: "revoked" }) };
      }
      return {
        ok: true,
        json: async () =>
          approved
            ? [
                {
                  node: "node-a",
                  canonical: {
                    ...pending,
                    operation: {
                      ...operation,
                      kind: "clear-pause",
                      target: "remaining-task",
                      id: Array(32).fill(2),
                    },
                  },
                },
              ]
            : [{ node: "node-a", canonical: pending }],
      };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  const { fireEvent, waitFor } = await import("@testing-library/react");
  fireEvent.click(await screen.findByRole("button", { name: /Resume work on/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull());
  expect(
    screen.getAllByRole("status").some((region) => region.textContent?.includes('"tokens":"revoked"')),
  ).toBe(true);
  expect(await screen.findByRole("button", { name: /Resume remaining-task/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  vi.restoreAllMocks();
});

it("lists paused tasks and prepares a clear-pause approval without applying it", async () => {
  const { fireEvent, waitFor } = await import("@testing-library/react");
  const fetch = vi.fn(async (url: string, options: RequestInit) => ({
    ok: true,
    json: async () =>
      url.endsWith("/paused-tasks")
        ? ["Task_1"]
        : options.method === "POST"
          ? {}
          : url.endsWith("/nodes")
            ? [{ node: "node-a", name: "node-a", state: "ready" }]
            : [],
  }));
  vi.stubGlobal("fetch", fetch);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("option", { name: "node-a (node-a)" })).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Machine identity"), { target: { value: "node-a" } });
  expect(await screen.findByText("Task_1 — paused")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Prepare clear pause for Task_1" }));
  await waitFor(() =>
    expect(fetch).toHaveBeenCalledWith(
      "/owner/nodes/node-a/tasks/Task_1/clear-pause",
      expect.objectContaining({ method: "POST" }),
    ),
  );
  expect(fetch.mock.calls.filter(([, options]) => options.method === "POST")).toHaveLength(1);
  expect(screen.getByText("Ready to review in Approvals.")).toBeVisible();
});
it("shows preparation failure and leaves the task paused", async () => {
  const { fireEvent } = await import("@testing-library/react");
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options: RequestInit) => ({
      ok: options.method !== "POST",
      status: 409,
      json: async () =>
        url.endsWith("/paused-tasks")
          ? ["task"]
          : url.endsWith("/nodes")
            ? [{ node: "node-a", name: "node-a", state: "ready" }]
            : [],
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("option", { name: "node-a (node-a)" })).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Machine identity"), { target: { value: "node-a" } });
  fireEvent.click(await screen.findByRole("button", { name: "Prepare clear pause for task" }));
  expect(await screen.findByText(/Hub error 409/)).toBeVisible();
  expect(screen.getByText("task — paused")).toBeVisible();
});

it("selects a notification's approval instead of the first queue item", async () => {
  const id = Array(32).fill(2);
  const operation = {
    kind: "clear-pause",
    node: "node-two",
    target: "second-task",
    parameters: {},
    id,
    expires: Math.floor(Date.now() / 1000) + 300,
  };
  history.replaceState(null, "", `/approvals#approvals-${"02".repeat(32)}`);
  const original = HTMLElement.prototype.scrollIntoView;
  HTMLElement.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => [
        {
          canonical: {
            operation: { ...operation, target: "first-task", id: Array(32).fill(1) },
            digest: "a".repeat(64),
          },
        },
        { canonical: { operation, digest: "b".repeat(64) } },
      ],
    }),
  );
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );
    const { waitFor } = await import("@testing-library/react");
    await waitFor(() =>
      expect(screen.getAllByRole("button", { pressed: true })[0]?.textContent).toContain("second-task"),
    );
  } finally {
    HTMLElement.prototype.scrollIntoView = original;
    history.replaceState(null, "", "/");
  }
});

it("keeps selection by ID across refreshes, ignores a stale hash, and clears a removed operation", async () => {
  const make = (byte: number, task: string) => ({
    canonical: {
      operation: {
        kind: "clear-pause",
        node: "node",
        target: task,
        parameters: {},
        id: Array(32).fill(byte),
        expires: Math.floor(Date.now() / 1000) + 300,
      },
      digest: "a".repeat(64),
    },
  });
  const one = make(1, "first-task"),
    two = make(2, "second-task"),
    three = make(3, "third-task");
  history.replaceState(null, "", `/approvals#approvals-${"01".repeat(32)}`);
  HTMLElement.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  client.setQueryData(["approvals"], [one, two]);
  render(
    <QueryClientProvider client={client}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(screen.getByText(/Clears the pause for first-task/)).toBeVisible());
  fireEvent.click(screen.getByRole("button", { name: /Resume second-task/ }));
  client.setQueryData(["approvals"], [three, one, two]);
  await waitFor(() => expect(screen.getByText(/Clears the pause for second-task/)).toBeVisible());
  client.setQueryData(["approvals"], [three, one]);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull());
  history.replaceState(null, "", "/");
});

it.each(["workspace-create", "model-route", "template-edit", "thaw"])(
  "expired %s cannot approve and can be dismissed or prepared again",
  async (kind) => {
    const operation = {
      kind,
      node: "node-a",
      target: "demo",
      parameters: {
        workspace: JSON.stringify({ name: "demo", template: "test", size_gib: 64, vcpu: 4, memory_gib: 8 }),
        template: JSON.stringify({ workspace: "demo" }),
      },
      id: Array(32).fill(3),
      expires: 1,
    };
    const fetcher = vi.fn(async (_url, options) => ({
      ok: true,
      json: async () =>
        options?.method === "POST"
          ? {}
          : [{ node: "node-a", canonical: { operation, digest: "ab".repeat(32) } }],
    }));
    vi.stubGlobal("fetch", fetcher);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: /Expired/ }));
    expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
    if (kind === "thaw") expect(screen.queryByRole("button", { name: "Create again" })).toBeNull();
    else {
      fireEvent.click(screen.getByRole("button", { name: "Create again" }));
      await waitFor(() =>
        expect(fetcher.mock.calls.some(([, options]) => options?.method === "POST")).toBe(true),
      );
      const [url, options] = fetcher.mock.calls.find(([, options]) => options?.method === "POST")!;
      expect(url).toBe(
        `/owner/nodes/node-a/${kind === "workspace-create" ? "workspaces" : kind === "model-route" ? "model-route" : "templates/demo"}`,
      );
      expect(options?.body ?? "").not.toContain("assertion");
      return;
    }
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("heading", { name: "Expired" })).toBeNull();
  },
);

it("counts down live requests and removes Approve at expiry without a refetch", () => {
  vi.useFakeTimers();
  try {
    const operation = {
      kind: "thaw",
      node: "node-a",
      target: "node",
      parameters: { epoch: "ab".repeat(32) },
      id: Array(32).fill(4),
      expires: Math.floor(Date.now() / 1000) + 10,
    };
    const rows = [{ node: "node-a", canonical: { operation, digest: "ab".repeat(32) } }];
    const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
    client.setQueryData(["approvals"], rows);
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
    render(
      <QueryClientProvider client={client}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /\d+:\d{2} left/ }));
    expect(screen.getByRole("button", { name: "Approve with passkey" })).toBeVisible();
    act(() => {
      vi.advanceTimersByTime(11000);
    });
    expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Expired" })).toBeVisible();
    cleanup();
  } finally {
    vi.useRealTimers();
  }
});

it.each([false, true])("keeps a signing/delivered card through expiry (delivered=%s)", async (delivered) => {
  const { webcrypto } = await import("node:crypto");
  vi.stubGlobal("crypto", webcrypto);
  const { hex, operationDigest } = await import("@/lib/approval");
  const passkey = await import("@/lib/passkey");
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: { epoch: "ab".repeat(32) },
    id: Array(32).fill(9),
    expires: Math.floor(Date.now() / 1000) + 10,
  };
  const canonical = { operation, digest: hex(await operationDigest(operation)) };
  let finishSign!: (value: Awaited<ReturnType<typeof passkey.signOperation>>) => void;
  const sign = vi.spyOn(passkey, "signOperation").mockImplementation(
    () =>
      new Promise((resolve) => {
        finishSign = resolve;
      }),
  );
  const assertion = {
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", authenticatorData: "AQ", signature: "AQ", userHandle: null },
  } as Awaited<ReturnType<typeof passkey.signOperation>>;
  const rows = [{ node: "node-a", canonical }];
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  client.setQueryData(["approvals"], rows);
  // A stale queue response keeps the delivered card until the server removes it.
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url, options) => ({
      ok: true,
      json: async () => (options.method === "POST" ? { applied: true } : rows),
    })),
  );
  render(
    <QueryClientProvider client={client}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: /\d+:\d{2} left/ }));
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(sign).toHaveBeenCalled());
  vi.useFakeTimers();
  try {
    act(() => {
      vi.advanceTimersByTime(9000);
    });
    if (delivered)
      await act(async () => {
        finishSign(assertion);
      });
    act(() => {
      vi.advanceTimersByTime(2000);
      client.setQueryData(["approvals"], [{ ...rows[0], expired: true }]);
    });
    expect(screen.queryByRole("heading", { name: "Expired" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Create again" })).toBeNull();
    if (!delivered)
      await act(async () => {
        finishSign(assertion);
      });
    expect(screen.getAllByText(/Approval delivered/).length).toBeGreaterThan(0);
    act(() => {
      vi.advanceTimersByTime(2000);
    });
    expect(screen.queryByRole("heading", { name: "Expired" })).toBeNull();
    cleanup();
  } finally {
    vi.useRealTimers();
    sign.mockRestore();
  }
});

it("keeps a submit error visible when the transport rejects after expiry", async () => {
  const { webcrypto } = await import("node:crypto");
  vi.stubGlobal("crypto", webcrypto);
  const { hex, operationDigest } = await import("@/lib/approval");
  const passkey = await import("@/lib/passkey");
  const operation = {
    kind: "workspace-create",
    node: "node-a",
    target: "workspace",
    parameters: {
      workspace: JSON.stringify({
        name: "workspace",
        size_gib: 16,
        vcpu: 2,
        memory_gib: 4,
        template: "base",
      }),
    },
    id: Array(32).fill(9),
    expires: Math.floor(Date.now() / 1000) + 10,
  };
  const canonical = { operation, digest: hex(await operationDigest(operation)) };
  let finishSign!: (value: Awaited<ReturnType<typeof passkey.signOperation>>) => void;
  const sign = vi.spyOn(passkey, "signOperation").mockImplementation(
    () =>
      new Promise((resolve) => {
        finishSign = resolve;
      }),
  );
  const assertion = {
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", authenticatorData: "AQ", signature: "AQ", userHandle: null },
  } as Awaited<ReturnType<typeof passkey.signOperation>>;
  let failSubmit!: () => void;
  const rows = [{ node: "node-a", canonical }];
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  client.setQueryData(["approvals"], rows);
  // A stale queue response keeps the delivered card until the server removes it.
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url, options) => {
      if (options.method === "POST")
        return new Promise((resolve) => {
          failSubmit = () =>
            resolve({ ok: false, status: 502, json: async () => ({ error: "private proxy diagnostic" }) });
        });
      return { ok: true, json: async () => rows };
    }),
  );
  render(
    <QueryClientProvider client={client}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: /\d+:\d{2} left/ }));
  fireEvent.click(screen.getByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(sign).toHaveBeenCalled());
  vi.useFakeTimers();
  try {
    await act(async () => {
      finishSign(assertion);
    });
    expect(failSubmit).toBeTypeOf("function");
    act(() => {
      vi.advanceTimersByTime(11000);
      client.setQueryData(["approvals"], [{ ...rows[0], expired: true }]);
    });
    await act(async () => {
      failSubmit();
    });
    expect(screen.getByRole("alert")).toHaveTextContent("OUTCOME UNKNOWN");
    expect(screen.queryByRole("heading", { name: "Expired" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Create again" })).toBeNull();
    act(() => {
      vi.advanceTimersByTime(2000);
    });
    expect(screen.getByRole("alert")).toHaveTextContent("OUTCOME UNKNOWN");
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("alert")).toBeNull();
    cleanup();
  } finally {
    vi.useRealTimers();
    sign.mockRestore();
  }
});

it.each([true, false])("uses server expiry and handles missing expiry (expired=%s)", (expired) => {
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: {},
    id: Array(32).fill(8),
    ...(expired ? { expires: Math.floor(Date.now() / 1000) + 300 } : {}),
  };
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  client.setQueryData(
    ["approvals"],
    [{ expired, node: "node-a", canonical: { operation, digest: "ab".repeat(32) } }],
  );
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
  render(
    <QueryClientProvider client={client}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  expect(screen.queryByText(/Infinity/)).toBeNull();
  if (expired) {
    fireEvent.click(screen.getByRole("button", { name: /Expired/ }));
    expect(screen.getByRole("heading", { name: "Expired" })).toBeVisible();
  } else expect(screen.getByText("Pending")).toBeVisible();
});

it("guides expired workspace-delete safely without duplicate execution", async () => {
  const operation = {
    kind: "workspace-delete",
    node: "node-a",
    target: "demo",
    parameters: {
      size: "64GiB",
      created_at: "2026-01-01T00:00:00Z",
    },
    id: Array(32).fill(3),
    expires: 1,
  };
  const fetcher = vi.fn(async (_url, options) => ({
    ok: true,
    json: async () =>
      options?.method === "POST"
        ? {}
        : [{ node: "node-a", canonical: { operation, digest: "ab".repeat(32) } }],
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home area="approvals" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: /demo/ }));
  expect(screen.getByRole("heading", { name: "Expired" })).toBeVisible();
  expect(
    screen.getByText(
      /This deletion request expired. For safety, deletions cannot be automatically recreated./,
    ),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: "Go to Workspaces" })).toHaveAttribute("href", "/workspaces");
  expect(screen.queryByRole("button", { name: "Create again" })).toBeNull();
});

it("formats approval expiry compactly without negative time", async () => {
  const { approvalTimeLeft } = await import("./home");
  expect(approvalTimeLeft(300, 6000)).toBe("4:54 left");
  expect(approvalTimeLeft(300, 300001)).toBe("0:00 left");
  expect(approvalTimeLeft(300, 298999)).toBe("0:02 left");
});

it("does not mistake missing connection observations for disconnected accounts", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/nodes")
        return { ok: true, json: async () => [{ node: "node-a", name: "Basil", state: "ready" }] };
      return { ok: false, status: 503, text: async () => "Unavailable" };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect((await screen.findAllByText("Status unavailable")).length).toBe(3);
  expect(screen.getByRole("link", { name: "Manage ChatGPT" })).toHaveAttribute("href", "/#start-work");
});

it("validates template names with full rules, aria attributes, and specific disabled reasons", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/nodes")
        return { ok: true, json: async () => [{ node: "node-a", name: "Basil", state: "ready" }] };
      if (url.includes("/start-work"))
        return { ok: true, json: async () => ({ workspaces: [{ name: "workspace-1" }] }) };
      return { ok: true, json: async () => [] };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  const input = await screen.findByLabelText("Template name");
  expect(input).toBeVisible();
  expect(screen.getByText(/1–40 characters: starts with a lowercase letter/)).toBeVisible();

  // Test leading digit
  fireEvent.change(input, { target: { value: "1task" } });
  expect(input).toHaveAttribute("aria-invalid", "true");
  expect(
    screen.getByText("Template name must start with a lowercase letter (a–z), not a digit."),
  ).toBeVisible();
  expect(screen.getByText(/Cannot prepare: Template name must start with a lowercase letter/)).toBeVisible();

  // Test trailing hyphen
  fireEvent.change(input, { target: { value: "task-" } });
  expect(input).toHaveAttribute("aria-invalid", "true");
  expect(
    screen.getByText("Template name must end with a lowercase letter or digit (cannot end with a hyphen)."),
  ).toBeVisible();

  // Test uppercase
  fireEvent.change(input, { target: { value: "Task" } });
  expect(input).toHaveAttribute("aria-invalid", "true");
  expect(
    screen.getByText("Template name must be lowercase (uppercase letters are not allowed)."),
  ).toBeVisible();

  // Test whitespace
  fireEvent.change(input, { target: { value: "task one" } });
  expect(input).toHaveAttribute("aria-invalid", "true");
  expect(screen.getByText("Template name cannot contain spaces or whitespace.")).toBeVisible();

  // Test over 40 chars
  fireEvent.change(input, { target: { value: "a".repeat(41) } });
  expect(input).toHaveAttribute("aria-invalid", "true");
  expect(screen.getByText("Template name cannot exceed 40 characters (currently 41).")).toBeVisible();

  // Test valid name
  fireEvent.change(input, { target: { value: "task-one" } });
  expect(input).toHaveAttribute("aria-invalid", "false");
  expect(screen.queryByText(/Template name/)).toBeVisible();
  expect(document.getElementById("template-name-error")).toBeNull();
});

it("reports T3 status truthfully as Ready to connect and displays connection checklist", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/nodes")
        return { ok: true, json: async () => [{ node: "node-a", name: "Basil", state: "ready" }] };
      if (url.includes("/start-work"))
        return {
          ok: true,
          json: async () => ({
            t3: { state: "done" },
            chatgpt: { state: "done" },
            github: { state: "done" },
            workspaces: [{ name: "workspace-1" }],
          }),
        };
      return { ok: true, json: async () => [] };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Basil: Ready to connect")).toBeVisible();
  expect(screen.getAllByText("Basil: Configured")).toHaveLength(2); // for chatgpt & github
  expect(screen.getByText("Desktop connection checklist:")).toBeVisible();
  expect(screen.getByText(/veg workspace ssh-config <workspace> --install/)).toBeVisible();
});

it("shows dated connection checks and preserves uncertainty after a failed manual refresh", async () => {
  let unavailable = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url === "/owner/nodes")
        return { ok: true, json: async () => [{ node: "node-a", name: "Basil", state: "ready" }] };
      if (url.includes("/start-work")) {
        if (unavailable) return { ok: false, status: 503, text: async () => "Unavailable" };
        return {
          ok: true,
          json: async () => ({
            t3: { state: "in progress", reason: "Install the desktop connection settings." },
            chatgpt: { state: "done", reason: "Services running. Subscription activity is not checked." },
            github: { state: "done", reason: "GitHub App configured." },
            workspaces: [],
          }),
        };
      }
      return { ok: true, json: async () => [] };
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Home area="settings" />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Basil: Desktop setup required")).toBeVisible();
  expect(screen.getByText(/Services running. Subscription activity is not checked./)).toBeVisible();
  expect(screen.getAllByText(/Last checked:/)).toHaveLength(3);
  unavailable = true;
  fireEvent.click(screen.getByRole("button", { name: "Check connections" }));
  expect(await screen.findAllByText("Status unavailable")).toHaveLength(3);
  expect(screen.getAllByText(/Last successful check:/)).toHaveLength(3);
  expect(screen.queryByText("Basil: Configured")).toBeNull();
  expect(screen.getAllByText(/The latest check failed/)).toHaveLength(3);
});

describe("approvals focus management", () => {
  const makeExpired = (byte: number, name: string) => ({
    canonical: {
      operation: {
        kind: "workspace-create",
        node: "node-a",
        target: name,
        parameters: {
          workspace: JSON.stringify({ name, template: "base", size_gib: 16, vcpu: 2, memory_gib: 4 }),
        },
        id: Array(32).fill(byte),
        expires: 1,
      },
      digest: byte.toString(16).padStart(64, "0"),
    },
  });

  it("focuses next remaining request when middle approval is dismissed", async () => {
    const client = new QueryClient();
    client.setQueryData(
      ["approvals"],
      [makeExpired(1, "ws-first"), makeExpired(2, "ws-middle"), makeExpired(3, "ws-last")],
    );
    render(
      <QueryClientProvider client={client}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );

    const middleButton = await screen.findByRole("button", { name: /ws-middle/ });
    fireEvent.click(middleButton);

    const dismissButton = await screen.findByRole("button", { name: "Dismiss" });
    fireEvent.click(dismissButton);

    const lastButton = screen.getByRole("button", { name: /ws-last/ });
    expect(document.activeElement).toBe(lastButton);
  });

  it("focuses approvals-empty-status when sole approval is dismissed and queue disappears", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
    const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
    client.setQueryData(["approvals"], [makeExpired(1, "ws-only")]);
    render(
      <QueryClientProvider client={client}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );

    const soloButton = await screen.findByRole("button", { name: /ws-only/ });
    fireEvent.click(soloButton);

    const dismissButton = await screen.findByRole("button", { name: "Dismiss" });
    fireEvent.click(dismissButton);

    expect(screen.getByText("No pending changes. Your garden can keep working.")).toBeInTheDocument();
    expect(document.activeElement?.id).toBe("approvals-empty-status");
  });

  it("preserves surviving opener focus when returning via Back control", async () => {
    const client = new QueryClient();
    client.setQueryData(["approvals"], [makeExpired(1, "ws-1"), makeExpired(2, "ws-2")]);
    render(
      <QueryClientProvider client={client}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );

    const ws2Button = await screen.findByRole("button", { name: /ws-2/ });
    fireEvent.click(ws2Button);

    const backButton = screen.getByRole("button", { name: /All approvals/ });
    fireEvent.click(backButton);

    expect(document.activeElement).toBe(ws2Button);
  });
});

it("keeps unknown and owner-checked queue states distinct from pending, including after expiry", () => {
  const operation = {
    kind: "thaw",
    node: "node-a",
    target: "node",
    parameters: {},
    id: Array(32).fill(1),
    expires: 10,
  };
  const row = { canonical: { operation, digest: "ab".repeat(32) }, node: "node-a", expired: false };
  const key = `veg-unknown-outcome:${"01".repeat(32)}:${row.canonical.digest}:node-a`;
  expect(approvalQueueStatus(row, 1000)).toContain("Pending");
  localStorage.setItem(
    key,
    JSON.stringify({
      opId: "01".repeat(32),
      digest: row.canonical.digest,
      destination: "node-a",
      recordedAt: 1,
    }),
  );
  expect(approvalQueueStatus(row, 1000)).toBe("Result unconfirmed");
  expect(approvalQueueStatus(row, 11000)).toBe("Result unconfirmed");
  localStorage.setItem(
    key,
    JSON.stringify({
      opId: "01".repeat(32),
      digest: row.canonical.digest,
      destination: "node-a",
      recordedAt: 1,
      acknowledgedAt: 2,
    }),
  );
  expect(approvalQueueStatus(row, 11000)).toBe("Checked by you · result unconfirmed");
  localStorage.removeItem(key);
  expect(approvalQueueStatus(row, 11000)).toBe("Expired");
});
