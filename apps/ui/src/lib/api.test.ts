import { ApiError, HubUnreachable, LOST_AFTER, request } from "./api";
import { hubLinkForTests, hubStale, resetHubLinkForTests } from "./hub-link";

afterEach(() => vi.unstubAllGlobals());
it("preserves workspace refusal messages and status", async () => {
  const message = "The configured model broker is unreachable. Start veg-broker.service before continuing.";
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(message, { status: 409 })));
  const error = await request("POST", "/owner/nodes/hub/workspaces", {}).catch((e: unknown) => e);
  expect(error).toBeInstanceOf(ApiError);
  expect(error).toMatchObject({ status: 409, message });
});
it("does not expose arbitrary diagnostic bodies from other routes", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("private /internal/path", { status: 500 })));
  await expect(request("POST", "/owner/nodes/hub/thaw")).rejects.toThrow("Hub error 500");
});

it.each([401, 403, 422, 429, 502])("hides non-refusal workspace responses (%s)", async (status) => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(new Response("<html>Access or diagnostic</html>", { status })),
  );
  await expect(request("POST", "/owner/nodes/hub/workspaces", {})).rejects.toThrow(`Hub error ${status}`);
});

it("shows the closed approval failure supplied by the hub", async () => {
  const message = "The workspace could not be created: the approval expired. Create it again.";
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(message, { status: 409 })));
  await expect(request("POST", "/owner/approvals", {})).rejects.toThrow(message);
});

it("explains unconfirmed approvals without exposing non-409 diagnostic bodies", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("private /internal/path", { status: 502 })));
  await expect(request("POST", "/owner/approvals", {})).rejects.toThrow(
    "The machine did not confirm the result. Check its state before creating another request.",
  );
});

it("carries node refusals for system replacement and recovery", async () => {
  const message = "workspace has active task bindings; stop tasks or force template refresh";
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(message, { status: 409 })),
  );
  await expect(request("POST", "/owner/updates/packages", {})).rejects.toThrow(message);
  await expect(request("POST", "/owner/nodes/hub/workspaces/demo/restore", {})).rejects.toThrow(message);
});

describe("a hub that does not answer", () => {
  beforeEach(() => {
    resetHubLinkForTests();
    vi.useFakeTimers();
  });
  afterEach(() => vi.useRealTimers());
  const silent = () =>
    vi.fn(
      (_url: string, init: RequestInit) =>
        new Promise<Response>((_resolve, reject) =>
          init.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError"))),
        ),
    );
  it("gives up on a request the hub accepted and never answered", async () => {
    vi.stubGlobal("fetch", silent());
    const result = request("GET", "/owner/nodes").catch((e: unknown) => e);
    await vi.advanceTimersByTimeAsync(20_000);
    expect(await result).toMatchObject({ reason: "timeout" });
    expect(await result).toBeInstanceOf(HubUnreachable);
    expect(hubStale(hubLinkForTests())).toBe(true);
  });
  it("lets a write wait as long as the hub lets a machine take", async () => {
    vi.stubGlobal("fetch", silent());
    let settled = false;
    const result = request("POST", "/owner/nodes/hub/workspaces/demo/checkpoint").catch((e: unknown) => {
      settled = true;
      return e;
    });
    await vi.advanceTimersByTimeAsync(900_000);
    expect(settled).toBe(false);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(await result).toBeInstanceOf(HubUnreachable);
  });
  it.each(["start", "stop?kind=windows"])(
    "follows a %s in the hub's list after six minutes",
    async (action) => {
      vi.stubGlobal("fetch", silent());
      const result = request("POST", `/owner/nodes/hub/workspaces/demo/${action}`).catch((e: unknown) => e);
      await vi.advanceTimersByTimeAsync(LOST_AFTER * 1000);
      expect(await result).toMatchObject({ reason: "timeout" });
      // The machine was silent, not the hub.
      expect(hubStale(hubLinkForTests())).toBe(false);
    },
  );
  it("counts a failed connection as silence and the next answer as recovery", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("Failed to fetch")));
    await expect(request("GET", "/owner/nodes")).rejects.toMatchObject({ reason: "network" });
    expect(hubStale(hubLinkForTests())).toBe(true);
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(Response.json([])));
    await request("GET", "/owner/nodes");
    expect(hubStale(hubLinkForTests())).toBe(false);
  });
  it.each([
    ["a proxy error page", "/owner/nodes", 502, "text/html", true],
    ["a proxy timeout", "/owner/nodes", 524, "text/plain", true],
    ["a hub that is up but not serving", "/owner/nodes", 503, "text/plain", true],
    ["a proxy page on a machine's path", "/owner/nodes/a/start-work", 502, "text/html", true],
    ["the hub saying one machine is unreachable", "/owner/nodes/a/start-work", 503, "text/plain", false],
    ["a refusal", "/owner/nodes", 403, "text/html", false],
  ])("treats %s correctly", async (_name, path, status, type, stale) => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(new Response("x", { status, headers: { "content-type": type } })),
    );
    await request("GET", path).catch(() => undefined);
    expect(hubStale(hubLinkForTests())).toBe(stale);
  });
  it("does not take a proxy giving up on a slow write for a silent hub", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(new Response("x", { status: 524, headers: { "content-type": "text/html" } })),
    );
    await request("POST", "/owner/nodes/a/workspaces/demo/start").catch(() => undefined);
    expect(hubStale(hubLinkForTests())).toBe(false);
  });
});

it("calls a redirect to a sign-in page an expired sign-in, not a silent hub", async () => {
  resetHubLinkForTests();
  const fetcher = vi.fn().mockResolvedValue({ type: "opaqueredirect", status: 0, ok: false });
  vi.stubGlobal("fetch", fetcher);
  const error = await request("GET", "/owner/nodes").catch((e: unknown) => e);
  expect(error).toBeInstanceOf(HubUnreachable);
  expect(error).toMatchObject({ reason: "signed-out" });
  expect(fetcher.mock.calls[0]?.[1]).toMatchObject({ redirect: "manual" });
  expect(hubLinkForTests()).toMatchObject({ signedOut: true });
  expect(hubStale(hubLinkForTests())).toBe(true);
});
it("asks once more after a read was cut off, and never repeats a change", async () => {
  const fetch = vi
    .fn()
    .mockRejectedValueOnce(new TypeError("network changed"))
    .mockResolvedValue(new Response("[]"));
  vi.stubGlobal("fetch", fetch);
  await expect(request("GET", "/owner/nodes")).resolves.toEqual([]);
  expect(fetch).toHaveBeenCalledTimes(2);
  const change = vi.fn().mockRejectedValue(new TypeError("network changed"));
  vi.stubGlobal("fetch", change);
  await expect(request("POST", "/owner/panic")).rejects.toBeInstanceOf(HubUnreachable);
  expect(change).toHaveBeenCalledTimes(1);
});
