import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Authentication } from "./authentication";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});
const cancelled =
  "Passkey creation was cancelled or interrupted. Your setup code was not used up — choose Create your passkey to try again.";
it.each([
  ["Error", cancelled],
  ["NotAllowedError", cancelled],
  ["InvalidStateError", "This device already has your current passkey. Sign in with it."],
])("keeps the code when WebAuthn fails with %s", async (name, message) => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  const fetch = vi.fn().mockResolvedValue({
    ok: true,
    json: async () => ({
      publicKey: {
        challenge: "AQ",
        rp: { id: "owner.example.test", name: "Owner" },
        user: { id: "Ag", name: "owner", displayName: "Owner" },
        pubKeyCredParams: [{ type: "public-key", alg: -7 }],
      },
    }),
  });
  vi.stubGlobal("fetch", fetch);
  const create = vi.fn().mockRejectedValue(Object.assign(new Error(), { name }));
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { create } });
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "DEAD-BEEF-0123-4567-89AB-CDEF-0123-4567" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  await waitFor(() => expect(create).toHaveBeenCalledOnce());
  expect(fetch).toHaveBeenCalledWith(
    "/auth/bootstrap",
    expect.objectContaining({
      method: "POST",
      credentials: "same-origin",
      body: JSON.stringify({ action: "start", code: "deadbeef0123456789abcdef01234567" }),
    }),
  );
  expect(screen.getByLabelText("Setup code")).toHaveValue("DEAD-BEEF-0123-4567-89AB-CDEF-0123-4567");
  expect(await screen.findByRole("alert")).toHaveTextContent(message);
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(2));
});

it("signs in automatically after node-verified registration", async () => {
  const passkey = await import("@/lib/passkey");
  const response = {
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", attestationObject: "AQ", transports: [] },
  };
  vi.spyOn(passkey, "credentialJSON").mockReturnValue(response);
  const signIn = vi.spyOn(passkey, "signIn").mockResolvedValue();
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        publicKey: {
          challenge: "AQ",
          rp: { id: "owner.example.test", name: "Owner" },
          user: { id: "AQ", name: "owner", displayName: "Owner" },
          pubKeyCredParams: [{ type: "public-key", alg: -7 }],
          extensions: { credBlob: "untrusted" },
        },
      }),
    }),
  );
  const create = vi.fn().mockResolvedValue(null);
  Object.defineProperty(navigator, "credentials", { configurable: true, value: { create } });
  const onSignedIn = vi.fn();
  Object.assign(window.location, { search: "?new-passkey", pathname: "/" });
  const leave = vi.spyOn(window.history, "replaceState");
  render(<Authentication credentialId="" setCredentialId={vi.fn()} onSignedIn={onSignedIn} />);
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "0123456789abcdef0123456789abcdef" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  await waitFor(() => expect(onSignedIn).toHaveBeenCalledOnce());
  expect(signIn).toHaveBeenCalledOnce();
  expect(leave).toHaveBeenCalledWith(null, "", "/");
  expect(create.mock.calls[0]?.[0].publicKey.extensions).toBeUndefined();
  expect(create.mock.calls[0]?.[0].publicKey.authenticatorSelection.userVerification).toBe("required");
  vi.restoreAllMocks();
});

it("offers sign in after finish succeeds but sign in fails", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "credentialJSON").mockReturnValue({
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", attestationObject: "AQ", transports: [] },
  });
  const signIn = vi
    .spyOn(passkey, "signIn")
    .mockRejectedValueOnce(new Error("cancelled"))
    .mockResolvedValue();
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        publicKey: {
          challenge: "AQ",
          rp: { id: "owner.example.test", name: "Owner" },
          user: { id: "AQ", name: "owner", displayName: "Owner" },
          pubKeyCredParams: [],
        },
      }),
    }),
  );
  Object.defineProperty(navigator, "credentials", {
    configurable: true,
    value: { create: vi.fn().mockResolvedValue(null) },
  });
  Object.assign(window.location, { search: "?new-passkey", pathname: "/" });
  const leave = vi.spyOn(window.history, "replaceState");
  const done = vi.fn();
  render(<Authentication credentialId="" setCredentialId={vi.fn()} onSignedIn={done} />);
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "0123456789abcdef0123456789abcdef" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Your passkey is set up — sign in");
  // Reloading now offers signing in instead of asking for the used code.
  expect(leave).toHaveBeenCalledWith(null, "", "/");
  fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
  await waitFor(() => expect(done).toHaveBeenCalledOnce());
  expect(signIn).toHaveBeenCalledTimes(2);
  vi.restoreAllMocks();
});

it("explains a failed start with the remaining attempts", async () => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  let attempts = 5;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_path, init) => {
      if (JSON.parse(init.body).action === "start") {
        attempts--;
        return { ok: false, status: 403 };
      }
      return { ok: true, json: async () => ({ attempts_left: attempts }) };
    }),
  );
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  await screen.findByText("5 attempts left");
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "00000000000000000000000000000000" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("That code didn't work — 4 attempts left");
});

it.each(["locked", "expired", "refused"])("offers root-console recovery when %s", async (state) => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(
      state === "refused"
        ? { ok: false, status: 403 }
        : {
            ok: true,
            json: async () => (state === "expired" ? { expired: true } : { attempts_left: 0 }),
          },
    ),
  );
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  expect(await screen.findByRole("alert")).toHaveTextContent("Automatic setup is unavailable");
  expect(screen.getByRole("link", { name: "root-console recovery guide" })).toHaveAttribute(
    "href",
    "https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/access.md#root-console-recovery-fallback",
  );
  expect(screen.getByRole("button", { name: "Create your passkey" })).toBeDisabled();
});

it.each(["network", "503"])("a transient %s status failure is retried without recovery", async (failure) => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  vi.useFakeTimers();
  let calls = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => {
      calls++;
      if (calls === 1) {
        if (failure === "503") return { ok: false, status: 503 };
        throw new TypeError("network blip");
      }
      return { ok: true, json: async () => ({ attempts_left: 1 }) };
    }),
  );
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  await act(() => vi.advanceTimersByTimeAsync(1_000));
  expect(screen.getByText("1 attempt left")).toBeInTheDocument();
  expect(screen.queryByText(/Automatic setup is unavailable/)).toBeNull();
  expect(screen.getByRole("button", { name: "Create your passkey" })).toBeDisabled(); // no code entered yet
});

it("a failed request during start is not reported as a wrong code", async () => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_path, init) => {
      if (JSON.parse(init.body).action === "start") return { ok: false, status: 502 };
      return { ok: true, json: async () => ({ attempts_left: 5 }) };
    }),
  );
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  await screen.findByText("5 attempts left");
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "0123456789abcdef0123456789abcdef" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't reach your garden — try again");
  expect(screen.queryByText(/didn't work/)).toBeNull();
});

it("a 502 from the tunnel during a hub restart does not switch to recovery", async () => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  const fetch = vi.fn().mockResolvedValue({ ok: false, status: 502 });
  vi.stubGlobal("fetch", fetch);
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  expect(await screen.findByText("Couldn't reach your garden — try again")).toBeInTheDocument();
  expect(screen.queryByText(/Automatic setup is unavailable/)).toBeNull();
  // Cloudflare 5xx gets exactly one retry, not the 503 startup window.
  expect(fetch).toHaveBeenCalledTimes(2);
});

it("a single 502 is retried once and then shows the attempts left", async () => {
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  const fetch = vi
    .fn()
    .mockResolvedValueOnce({ ok: false, status: 502 })
    .mockResolvedValue({ ok: true, json: async () => ({ attempts_left: 4 }) });
  vi.stubGlobal("fetch", fetch);
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  expect(await screen.findByText("4 attempts left")).toBeInTheDocument();
  expect(fetch).toHaveBeenCalledTimes(2);
});

it("sustained 503 status shows startup unavailable with Check again and rechecks when healthy", async () => {
  vi.useFakeTimers();
  const fetch = vi.fn().mockResolvedValue({ ok: false, status: 503 });
  vi.stubGlobal("fetch", fetch);
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  await act(() => vi.advanceTimersByTimeAsync(59_999));
  expect(screen.getByText(/still starting/)).toBeInTheDocument();
  expect(screen.queryByRole("link", { name: "root-console recovery guide" })).toBeNull();
  expect(fetch.mock.calls.length).toBeGreaterThan(2);
  await act(() => vi.advanceTimersByTimeAsync(1));
  // Does NOT misclassify as expired code or show recovery alert
  expect(screen.queryByText(/Automatic setup is unavailable or the code has expired/)).toBeNull();
  expect(screen.queryByRole("link", { name: "root-console recovery guide" })).toBeNull();
  // Instead, shows startup unavailable and Check again button
  expect(screen.getByText(/still starting up or temporarily unreachable/)).toBeInTheDocument();
  // Service unavailable is a transport/server status, not an invalid code input
  expect(screen.getByLabelText("Setup code")).toHaveAttribute("aria-invalid", "false");
  const checkAgain = screen.getByRole("button", { name: "Check again" });
  expect(checkAgain).toBeVisible();

  // Recheck when healthy
  fetch.mockResolvedValue({ ok: true, json: async () => ({ attempts_left: 5 }) });
  fireEvent.click(checkAgain);
  await act(async () => {
    await vi.runAllTimersAsync();
  });
  expect(screen.getByText("5 attempts left")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Check again" })).toBeNull();
  expect(screen.queryByText(/temporarily unreachable/)).toBeNull();
});

it("offers signing in when the code was used and its page is gone", async () => {
  vi.stubGlobal("location", { search: "?new-passkey", pathname: "/" });
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 503 }));
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  expect(await screen.findByText(/still starting/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute("href", "/");
});

it("confirmed expired or 0 attempts definitively offers root-console recovery without check again", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ expired: true, attempts_left: 0 }),
    }),
  );
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Automatic setup is unavailable or the code has expired",
  );
  expect(screen.getByRole("link", { name: "root-console recovery guide" })).toHaveAttribute(
    "href",
    "https://github.com/ItsVej/VegetableOS/blob/master/docs/runbooks/access.md#root-console-recovery-fallback",
  );
  expect(screen.queryByRole("button", { name: "Check again" })).toBeNull();
  expect(screen.getByRole("button", { name: "Create your passkey" })).toBeDisabled();
});

it("bootstrap recovers after a prolonged startup within the retry window", async () => {
  vi.useFakeTimers();
  const fetch = vi.fn().mockResolvedValue({ ok: false, status: 503 });
  vi.stubGlobal("fetch", fetch);
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  await act(() => vi.advanceTimersByTimeAsync(30_000));
  fetch.mockResolvedValue({ ok: true, json: async () => ({ attempts_left: 5 }) });
  await act(() => vi.advanceTimersByTimeAsync(8_000));
  expect(screen.getByText("5 attempts left")).toBeInTheDocument();
  expect(screen.queryByText(/still starting|Automatic setup is unavailable/)).toBeNull();
});

it("checks owner status after a lost registration response instead of promising a retry", async () => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "createOwnerCredential").mockResolvedValue({} as PublicKeyCredential);
  vi.spyOn(passkey, "credentialJSON").mockReturnValue({
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", attestationObject: "AQ", transports: [] },
  });
  vi.stubGlobal("location", { origin: "https://owner.example.test", hostname: "owner.example.test" });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      if (url === "/auth/status") return { ok: true, json: async () => ({ owner: true, signed_in: false }) };
      const action = JSON.parse(String(init?.body)).action;
      if (action === "finish") throw new Error("response lost");
      return { ok: true, json: async () => (action === "status" ? { attempts_left: 5 } : { publicKey: {} }) };
    }),
  );
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "0123456789abcdef0123456789abcdef" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  expect(await screen.findByRole("button", { name: "Sign in" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Create your passkey" })).toBeNull();
  expect(screen.getByRole("alert")).toHaveTextContent("may already be registered");
  vi.restoreAllMocks();
});

it.each([
  ["used", 503, "may work already"],
  ["still good", 200, "was not saved"],
])("a replacement without an answer keeps the form when the code is %s", async (_, status, message) => {
  const passkey = await import("@/lib/passkey");
  vi.spyOn(passkey, "createOwnerCredential").mockResolvedValue({} as PublicKeyCredential);
  vi.spyOn(passkey, "credentialJSON").mockReturnValue({
    id: "AQ",
    rawId: "AQ",
    type: "public-key",
    clientExtensionResults: {},
    response: { clientDataJSON: "AQ", attestationObject: "AQ", transports: [] },
  });
  vi.stubGlobal("location", {
    origin: "https://owner.example.test",
    hostname: "owner.example.test",
    pathname: "/",
    search: "?new-passkey",
  });
  let finished = false;
  const fetch = vi.fn(async (_url: string, init?: RequestInit) => {
    const action = JSON.parse(String(init?.body)).action;
    if (action === "finish") {
      finished = true;
      throw new Error("response lost");
    }
    if (action !== "status") return { ok: true, json: async () => ({ publicKey: {} }) };
    const code = finished ? status : 200;
    return { ok: code === 200, status: code, json: async () => ({ attempts_left: 5 }) };
  });
  vi.stubGlobal("fetch", fetch);
  render(<Authentication credentialId="" setCredentialId={vi.fn()} />);
  fireEvent.change(screen.getByLabelText("Setup code"), {
    target: { value: "0123456789abcdef0123456789abcdef" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create your passkey" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(message);
  await waitFor(() => expect(screen.getByRole("button", { name: "Create your passkey" })).toBeEnabled());
  expect(screen.getByLabelText("Setup code")).toHaveValue("0123456789abcdef0123456789abcdef");
  expect(screen.queryAllByRole("button", { name: "Sign in" })).toHaveLength(status === 503 ? 1 : 0);
  // The owner's old passkey exists either way, so its status says nothing here.
  expect(fetch.mock.calls.some(([url]) => url === "/auth/status")).toBe(false);
  vi.restoreAllMocks();
});
