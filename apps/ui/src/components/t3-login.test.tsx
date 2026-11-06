import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { T3Login } from "./t3-login";
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
it("shows the validated device prompt, copies the code and connects", async () => {
  let state = { state: "idle" } as Record<string, unknown>;
  const fetch = vi.fn(async (_: string, options: { method: string }) => {
    if (options.method === "POST")
      state = { state: "waiting", url: "https://clerk.t3.codes/device", code: "BCDF-GHJK" };
    return { ok: true, json: async () => state };
  });
  vi.stubGlobal("fetch", fetch);
  const copy = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: copy } });
  render(<T3Login node="n" workspace="demo" />);
  await waitFor(() => expect(fetch).toHaveBeenCalled());
  fireEvent.click(screen.getByRole("button", { name: "Set up T3 Connect" }));
  expect(await screen.findByText("Approve in T3")).toBeVisible();
  expect(screen.getByRole("link", { name: "Open sign-in page" })).toHaveAttribute("target", "_blank");
  fireEvent.click(screen.getByRole("button", { name: "Copy code" }));
  expect(copy).toHaveBeenCalledWith("BCDF-GHJK");
  state = { state: "connected" };
  expect(await screen.findByText("Connected", {}, { timeout: 3000 })).toBeVisible();
  expect(screen.queryByText("BCDF-GHJK")).toBeNull();
});
it("offers retry after failure and cancellation while waiting", async () => {
  let state = "failed";
  const fetch = vi.fn(async (path: string, options: { method: string }) => {
    if (options.method === "POST") state = path.endsWith("/cancel") ? "cancelling" : "waiting";
    return { ok: true, json: async () => ({ state }) };
  });
  vi.stubGlobal("fetch", fetch);
  render(<T3Login node="n" workspace="demo" />);
  fireEvent.click(await screen.findByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Preparing T3 Connect…")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Cancel sign-in" }));
  expect(await screen.findByText("Cancelling…")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/nodes/n/workspaces/demo/t3-login/cancel",
    expect.objectContaining({ method: "POST" }),
  );
});

it.each(["idle", "connected"])("does not poll a terminal %s state indefinitely", async (state) => {
  vi.useFakeTimers();
  const fetch = vi.fn(async () => ({ ok: true, json: async () => ({ state }) }));
  vi.stubGlobal("fetch", fetch);
  render(<T3Login node="n" workspace="demo" />);
  await act(async () => {});
  expect(fetch).toHaveBeenCalledTimes(1);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(5000);
  });
  expect(fetch).toHaveBeenCalledTimes(1);
});

it("preserves the approval prompt through a transient polling failure", async () => {
  vi.useFakeTimers();
  let fail = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => {
      if (fail) throw new Error("offline");
      return {
        ok: true,
        json: async () => ({ state: "waiting", url: "https://clerk.t3.codes/device", code: "BCDF-GHJK" }),
      };
    }),
  );
  render(<T3Login node="n" workspace="demo" />);
  await act(async () => {});
  expect(screen.getByRole("link", { name: "Open sign-in page" })).toBeVisible();
  fail = true;
  await act(async () => {
    await vi.advanceTimersByTimeAsync(2000);
  });
  expect(screen.getByText(/Status unavailable/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Open sign-in page" })).toHaveAttribute(
    "href",
    "https://clerk.t3.codes/device",
  );
  expect(screen.getByText("BCDF-GHJK")).toBeVisible();
});

it("shows the node failure reason", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      json: async () => ({ state: "failed", reason: "T3 runtime download failed" }),
    })),
  );
  render(<T3Login node="n" workspace="demo" />);
  expect(await screen.findByText("T3 runtime download failed")).toBeInTheDocument();
});
