import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { approvalQueueStatus, Home } from "./home";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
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
  fireEvent.click(await screen.findByRole("button", { name: /^Thaw / }));
  fireEvent.click(await screen.findByRole("button", { name: "Approve with passkey" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull());
  expect(
    screen.getAllByRole("status").some((region) => region.textContent?.includes('"tokens":"revoked"')),
  ).toBe(true);
  expect(await screen.findByRole("button", { name: /Resume remaining-task/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Approve with passkey" })).toBeNull();
  // The request that told the owner what a thaw leaves to do has closed: the result says it.
  expect(
    screen.getByText(
      "node-a is thawing. Stop and start each workspace on it so its agents can use your models again.",
    ),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: /^Open node-a/ })).toHaveAttribute(
    "href",
    "/machines#machine-node-a",
  );
  vi.restoreAllMocks();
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

it.each(["workspace-create", "model-route", "thaw"])(
  "expired %s cannot approve and can be dismissed or prepared again",
  async (kind) => {
    const operation = {
      kind,
      node: "node-a",
      target: "demo",
      parameters: {
        workspace: JSON.stringify({ name: "demo", template: "test", size_gib: 64, vcpu: 4, memory_gib: 8 }),
        template: JSON.stringify({ workspace: "demo" }),
        broker_config: JSON.stringify({ route: "subscription" }),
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
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Dismiss" })));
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
      if (_url === "/owner/approvals" && options.method === "POST")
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
    expect(screen.getByRole("alert")).toHaveTextContent("Result unconfirmed");
    expect(screen.queryByRole("heading", { name: "Expired" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Create again" })).toBeNull();
    act(() => {
      vi.advanceTimersByTime(2000);
    });
    expect(screen.getByRole("alert")).toHaveTextContent("Result unconfirmed");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Dismiss" })));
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
  expect(screen.getByText(/This deletion request expired. To try again, return to Workspaces/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Go to Workspaces" })).toHaveAttribute("href", "/workspaces");
  expect(screen.queryByRole("button", { name: "Create again" })).toBeNull();
});

it("formats approval expiry compactly without negative time", async () => {
  const { approvalTimeLeft } = await import("./home");
  expect(approvalTimeLeft(300, 6000)).toBe("4:54 left");
  expect(approvalTimeLeft(300, 300001)).toBe("0:00 left");
  expect(approvalTimeLeft(300, 298999)).toBe("0:02 left");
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
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => [] }));
    const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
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
    await act(async () => fireEvent.click(dismissButton));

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
    await act(async () => fireEvent.click(dismissButton));

    expect(screen.getByText("No pending changes")).toBeInTheDocument();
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
  expect(approvalQueueStatus(row, 11000)).toBe("Result unconfirmed");
  localStorage.removeItem(key);
  expect(approvalQueueStatus(row, 11000)).toBe("Expired");
});

it("does not move focus to Approvals on initial load", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({ ok: true, json: async () => [] })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Home />
    </QueryClientProvider>,
  );
  await screen.findByText(/No pending changes/);
  expect(screen.getByRole("heading", { name: "Approvals" })).not.toHaveFocus();
  expect(screen.getByText(/No pending changes/)).not.toHaveFocus();
});

it("dismisses an unconfirmed deletion from the queue across reloads", async () => {
  const { clearUnknownOutcomeAdvisory, recordUnknownOutcomeAdvisory } = await import(
    "@/lib/unknown-advisory"
  );
  const opId = "13".repeat(32);
  const node = "node-a";
  const digest = "ab".repeat(32);
  const canonical = {
    operation: {
      kind: "workspace-delete",
      node,
      target: "demo",
      parameters: { size: "64GiB", created_at: "2026-01-01T00:00:00Z" },
      id: Array(32).fill(19),
      expires: 1,
    },
    digest,
  };
  recordUnknownOutcomeAdvisory({ opId, digest, destination: node, recordedAt: 1, acknowledgedAt: 2 });
  let queue = [{ node, canonical }];
  let completeDismiss: (() => void) | undefined;
  const dismissal = new Promise<void>((resolve) => {
    completeDismiss = resolve;
  });
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => {
    if (url === "/owner/approvals/dismiss" && options?.method === "POST") {
      expect(JSON.parse(String(options.body))).toEqual({ id: opId });
      await dismissal;
      queue = [];
    }
    return { ok: true, json: async () => (url === "/owner/approvals" ? queue : {}) };
  });
  vi.stubGlobal("fetch", fetcher);
  const mount = () =>
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Home area="approvals" />
      </QueryClientProvider>,
    );
  try {
    const { unmount } = mount();
    fireEvent.click(await screen.findByRole("button", { name: /Permanently delete workspace demo/ }));
    await screen.findByText(/You marked this as checked/);
    const dismiss = screen.getByRole("button", { name: "Dismiss" });
    fireEvent.click(dismiss);
    expect(dismiss).toBeDisabled();
    completeDismiss?.();
    await waitFor(() =>
      expect(fetcher.mock.calls.some(([url]) => url === "/owner/approvals/dismiss")).toBe(true),
    );
    await screen.findByText(/No pending changes/);
    expect(screen.queryByLabelText("1 pending")).toBeNull();
    unmount();
    mount();
    await screen.findByText(/No pending changes/);
    expect(screen.queryByText(/Permanently delete workspace demo/)).toBeNull();
  } finally {
    completeDismiss?.();
    clearUnknownOutcomeAdvisory(opId, digest, node);
  }
});

it.each(["established", "empty", "waiting"])(
  "opens adding a machine only when needed (%s)",
  async (state) => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) => ({
        ok: true,
        json: async () =>
          url === "/owner/nodes"
            ? state === "empty"
              ? []
              : [{ node: "one", name: "Basil", state: "Ready" }]
            : url === "/owner/adoption"
              ? state === "waiting"
                ? [
                    {
                      fingerprint: "a".repeat(64),
                      name: "",
                      state: "Discovered",
                      model: "Laptop",
                      disk_serial: "disk",
                    },
                  ]
                : []
              : url.endsWith("/start-work")
                ? { workspaces: [] }
                : url.endsWith("/metrics") && url !== "/owner/metrics"
                  ? { points: [] }
                  : [],
      })),
    );
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <Home area="machines" />
      </QueryClientProvider>,
    );
    await screen.findByText(
      state === "empty" ? "No machines here yet. Add one below to begin." : "0 workspaces",
    );
    const button = screen.getByRole("button", { name: "Add a machine" });
    await waitFor(() =>
      expect(button).toHaveAttribute("aria-expanded", state === "established" ? "false" : "true"),
    );
    if (state === "established") {
      expect(screen.queryByRole("heading", { name: /Add a machine to/ })).toBeNull();
      fireEvent.click(button);
    }
    expect(await screen.findByRole("heading", { name: /Add a machine to/ })).toBeVisible();
  },
);
