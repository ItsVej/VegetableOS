import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { explainT3Failure, T3Login } from "./t3-login";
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
  fireEvent.click(screen.getByRole("button", { name: "Sign in to T3 Connect" }));
  expect(await screen.findByText("Approve in T3")).toBeVisible();
  expect(screen.getByRole("link", { name: "Open sign-in page" })).toHaveAttribute("target", "_blank");
  fireEvent.click(screen.getByRole("button", { name: "Copy code" }));
  expect(copy).toHaveBeenCalledWith("BCDF-GHJK");
  state = { state: "connected" };
  // Setup finished is reported as such; live tunnel health is only visible in the T3 app.
  expect(
    await screen.findByText(/^Signed in\. Canopy started T3 Connect/, {}, { timeout: 3000 }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Sign in again" })).toBeVisible();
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
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Canopy couldn’t get T3 ready");
  expect(alert).toHaveTextContent("Check that this computer in your fleet is online");
  // One announcement: the polite status line is hidden while the alert shows.
  expect(screen.getByRole("status", { hidden: true })).toHaveAttribute("hidden");
  expect(screen.getByText("T3 runtime download failed")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
});

it("explains the account tunnel limit with the next step", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      json: async () => ({
        state: "failed",
        reason:
          "Your T3 account already uses all its T3 Connect machines (3). Unlink an unused one in the T3 app, then try again.",
      }),
    })),
  );
  render(<T3Login node="n" workspace="demo" />);
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Your T3 account has no free machines");
  expect(alert).toHaveTextContent("unlink a machine you no longer use");
});

it.each([
  ["failed", "T3 couldn't get its relay client. Try again.", "T3 couldn’t download its connection helper"],
  ["expired", "T3 sign-in timed out after 10 minutes", "Setup took longer than 10 minutes"],
  ["expired", null, "Setup took longer than 10 minutes"],
  ["failed", "Invalid T3 device code", "T3 sent a sign-in link Canopy doesn’t recognise"],
  ["failed", "T3 setup changed during runtime delivery; retry", "Setup changed while T3 was installing"],
  ["failed", "T3 login service unavailable", "Canopy lost contact with the sign-in"],
  ["failed", "T3 output unavailable", "Canopy lost contact with the sign-in"],
  ["failed", "T3 error output unavailable", "Canopy lost contact with the sign-in"],
  ["failed", "T3 output unavailable: Permission denied", "Canopy lost contact with the sign-in"],
  ["failed", "workspace command rate limit", "Too many attempts in a row"],
  ["failed", "node panic containment active; passkey thaw required", "This machine is frosted"],
  ["failed", "T3 runtime check failed", "Canopy couldn’t get T3 ready"],
  ["failed", "workspace must be Running", "This workspace is stopped"],
  ["failed", "node panic active; passkey thaw required", "This machine is frosted"],
  ["failed", "T3 runtime download already in progress; retry shortly", "T3 is still downloading"],
  ["failed", "Invalid T3 verification URL", "T3 sent a sign-in link Canopy doesn’t recognise"],
  ["failed", "T3 Connect must be enabled", "T3 Connect is not allowed for this workspace"],
  ["failed", "workspace restore pending", "This workspace is still being restored"],
  ["failed", "T3 login unavailable", "Canopy lost contact with the sign-in"],
  ["failed", "T3 up exited with code 1", "Signed in, but T3 Connect didn’t start"],
  ["failed", "T3 login exited with code 7: Permission denied", "T3 sign-in didn’t finish"],
  ["failed", "something new", "T3 Connect couldn’t be set up"],
  ["failed", null, "T3 Connect couldn’t be set up"],
])("maps %s / %s to plain guidance", (state, reason, title) => {
  expect(explainT3Failure(state, reason).title).toBe(title);
});
it("points Windows failures at Windows sign-in and SSH setup, not the Ubuntu SSH guide", () => {
  expect(explainT3Failure("failed", "Windows SSH is not ready", true).title).toBe(
    "Windows is still setting up SSH",
  );
  const up = explainT3Failure("failed", "T3 up exited with code 1", true);
  expect(up.body).toMatch(/nobody signed in to Windows/);
  expect(up.body).toMatch(/If it keeps failing, .*sign in as veg/);
  for (const reason of ["T3 login exited with code 1", "something new"]) {
    const windows = explainT3Failure("failed", reason, true).body;
    expect(windows).toMatch(/Windows desktop/);
    expect(windows).not.toMatch(/connect over SSH/i);
  }
  expect(explainT3Failure("failed", "T3 up exited with code 1").body).toMatch(/connect over SSH/);
});
