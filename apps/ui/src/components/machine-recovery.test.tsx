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
    json: async () =>
      options?.method === "POST" ? {} : path.endsWith("paused-tasks") ? ["demo"] : { frozen: true },
  }));
  vi.stubGlobal("fetch", fetcher);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MachineRecovery node="one" name="Basil" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Thaw Basil (needs passkey)" }));
  await screen.findByRole("link", { name: "Review in Approvals" });
  fireEvent.click(await screen.findByRole("button", { name: "Clear pause for demo (needs passkey)" }));
  await waitFor(() => expect(fetcher.mock.calls.filter(([, o]) => o?.method === "POST")).toHaveLength(2));
  expect(fetcher.mock.calls.filter(([, o]) => o?.method === "POST").map(([path]) => path)).toEqual([
    "/owner/nodes/one/thaw",
    "/owner/nodes/one/tasks/demo/clear-pause",
  ]);
  for (const [, options] of fetcher.mock.calls)
    expect(String(options?.body ?? "")).not.toContain("assertion");
});

it("keeps thaw off an online machine and names the Frost scope", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => ({
      ok: true,
      json: async () => (url.endsWith("/start-work") ? { frozen: false } : []),
    })),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MachineRecovery node="one" name="Basil" />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(screen.queryByRole("button", { name: /Thaw/ })).toBeNull());
  expect(screen.getByRole("button", { name: /^Frost Basil/ })).toHaveTextContent(
    "Stops every agent on Basil",
  );
  expect(screen.queryByRole("button", { name: /clear pause/ })).toBeNull();
});

it.each(["missing", "null", "unreachable"])(
  "keeps passkey thaw reachable when frozen state is %s",
  async (state) => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) =>
        url.endsWith("/start-work") && state === "unreachable"
          ? { ok: false, status: 503, text: async () => "Node unreachable" }
          : {
              ok: true,
              json: async () =>
                url.endsWith("/start-work") ? (state === "null" ? { frozen: null } : {}) : [],
            },
      ),
    );
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <MachineRecovery node="one" name="Basil" />
      </QueryClientProvider>,
    );
    await waitFor(() => expect(client.getQueryState(["start-work", "one"])?.fetchStatus).toBe("idle"));
    const thaw = await screen.findByRole("button", { name: "Thaw Basil (needs passkey)" });
    expect(thaw).toBeEnabled();
    fireEvent.click(thaw);
    expect(await screen.findByRole("link", { name: "Review in Approvals" })).toHaveAttribute(
      "href",
      "/settings/approvals",
    );
  },
);

it("shows thaw after Frost even though the machine identity remains Ready", async () => {
  HTMLDialogElement.prototype.showModal = function () {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function () {
    this.removeAttribute("open");
  };
  let frozen = false;
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => {
    if (options?.method === "POST" && url.endsWith("/panic")) frozen = true;
    return {
      ok: true,
      json: async () =>
        url === "/owner/nodes"
          ? [{ node: "one", name: "Basil", state: "Ready" }]
          : url.endsWith("/start-work")
            ? { frozen }
            : [],
    };
  });
  vi.stubGlobal("fetch", fetcher);
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <MachineRecovery node="one" name="Basil" />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(screen.queryByRole("button", { name: /Thaw/ })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: /^Frost Basil/ }));
  fireEvent.click(screen.getAllByRole("button", { name: /^Frost Basil/ }).at(-1)!);
  expect(await screen.findByRole("button", { name: "Thaw Basil (needs passkey)" })).toBeEnabled();
  expect(client.getQueryData(["start-work", "one"])).toEqual({ frozen: true });
});
