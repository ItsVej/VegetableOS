import { ApiError } from "./api";
import { startShellSession } from "./terminal-session";
import {
  clampSize,
  fromHex,
  MAX_BUFFERED_INPUT,
  MAX_INPUT_BYTES,
  normalizeHostKey,
  shellRequest,
  terminalFailure,
  toHex,
} from "./terminal";

const KEY = `ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI${"A".repeat(43)}`;

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("round-trips lowercase hex and rejects malformed hex", () => {
  expect(toHex(Uint8Array.of(0, 1, 15, 16, 255))).toBe("00010f10ff");
  expect(fromHex("00010F10ff")).toEqual(Uint8Array.of(0, 1, 15, 16, 255));
  expect(fromHex("")).toEqual(new Uint8Array());
  expect(fromHex("abc")).toBeUndefined();
  expect(fromHex("zz")).toBeUndefined();
});

it("clamps the terminal size to the backend limits", () => {
  expect(clampSize(1000, 1000)).toEqual({ cols: 512, rows: 256 });
  expect(clampSize(0, Number.NaN)).toEqual({ cols: 1, rows: 1 });
  expect(clampSize(80.9, 24.2)).toEqual({ cols: 80, rows: 24 });
});

it("accepts only one Ed25519 host key line and drops its comment", () => {
  expect(normalizeHostKey(`  ${KEY} veg@windows \r\n`)).toBe(KEY);
  expect(normalizeHostKey(KEY)).toBe(KEY);
  expect(normalizeHostKey("")).toBeUndefined();
  expect(normalizeHostKey(KEY.replace("ssh-ed25519", "ssh-rsa"))).toBeUndefined();
  expect(normalizeHostKey(`${KEY.slice(0, -1)}`)).toBeUndefined();
  expect(normalizeHostKey(`${KEY}\n${KEY}`)).toBeUndefined();
  expect(normalizeHostKey("ssh-ed25519 AAAA")).toBeUndefined();
});

it("explains terminal failures without showing a response body", () => {
  expect(terminalFailure(new ApiError(401))).toMatch(/sign in/i);
  expect(terminalFailure(new ApiError(404))).toMatch(/not found/i);
  expect(terminalFailure(new ApiError(409))).toMatch(/busy/i);
  expect(terminalFailure(new ApiError(502))).toBe("The terminal connection was lost.");
  expect(terminalFailure(new TypeError("fetch failed"))).toBe("The terminal connection was lost.");
});

type Call = { url: string; init: RequestInit; body: Record<string, unknown> };
function stubShell(responder: (call: Call, index: number) => unknown) {
  const calls: Call[] = [];
  let inFlight = 0;
  let overlapped = false;
  const fetch = vi.fn(async (url: string, init: RequestInit) => {
    const call = { url, init, body: JSON.parse(String(init.body)) } as Call;
    calls.push(call);
    inFlight++;
    overlapped ||= inFlight > 1;
    try {
      const result = await responder(call, calls.length - 1);
      if (result instanceof Response) return result;
      return { ok: true, status: 200, json: async () => result };
    } finally {
      inFlight--;
    }
  });
  vi.stubGlobal("fetch", fetch);
  return { calls, overlapped: () => overlapped };
}
const tick = (ms = 130) => vi.advanceTimersByTimeAsync(ms);
const events = () => {
  const received: Uint8Array[] = [];
  const statuses: [string, string | undefined][] = [];
  return {
    received,
    statuses,
    sink: {
      output: (bytes: Uint8Array) => {
        received.push(bytes);
      },
      status: (status: string, message?: string) => {
        statuses.push([status, message]);
      },
    },
  };
};
const base = { node: "node one", workspace: "my ws", windows: false, cols: 100, rows: 30 };

it("posts the guarded same-origin request to the encoded workspace path", async () => {
  const { calls } = stubShell(() => ({ state: "open", session: "s1" }));
  await shellRequest("node one", "my ws", { action: "open", windows: false });
  expect(calls[0]?.url).toBe("/owner/nodes/node%20one/workspaces/my%20ws/shell");
  expect(calls[0]?.init).toMatchObject({
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", "x-vegetableos-terminal": "1" },
  });
});

it("rejects a malformed response and an unsuccessful status", async () => {
  stubShell(() => ({ state: "bogus" }));
  await expect(shellRequest("n", "w", { action: "poll", windows: false })).rejects.toThrow();
  stubShell(() => ({ state: "open", session: "s", output: "abc" }));
  await expect(shellRequest("n", "w", { action: "poll", windows: false })).resolves.toMatchObject({
    output: "abc",
  });
  stubShell(() => new Response("<html>access</html>", { status: 403 }));
  await expect(shellRequest("n", "w", { action: "poll", windows: false })).rejects.toMatchObject({
    status: 403,
    message: "Hub error 403",
  });
});

it("opens, then polls one request at a time, passing UTF-8 split across polls as raw bytes", async () => {
  vi.useFakeTimers();
  const euro = [0xe2, 0x82, 0xac];
  const { calls, overlapped } = stubShell((_call, index) =>
    index === 0
      ? { state: "waiting", session: "s1", message: "Starting the shell" }
      : index === 1
        ? { state: "open", output: toHex(Uint8Array.of(0x41, euro[0] as number)) }
        : index === 2
          ? { state: "open", output: toHex(Uint8Array.of(euro[1] as number, euro[2] as number)) }
          : { state: "open" },
  );
  const seen = events();
  const session = startShellSession(base, seen.sink);
  await tick(0);
  expect(calls[0]?.body).toEqual({ action: "open", windows: false, cols: 100, rows: 30 });
  expect(seen.statuses).toEqual([["waiting", "Starting the shell"]]);
  await tick();
  expect(calls[1]?.body).toEqual({ action: "poll", windows: false, session: "s1" });
  await tick();
  await tick();
  expect(seen.received.map((bytes) => [...bytes])).toEqual([
    [0x41, 0xe2],
    [0x82, 0xac],
  ]);
  expect(new TextDecoder().decode(Uint8Array.of(0x41, ...euro))).toBe("A€");
  expect(seen.statuses.at(-1)).toEqual(["open", undefined]);
  expect(overlapped()).toBe(false);
  session.close();
});

it("sends the Windows host key on open only", async () => {
  vi.useFakeTimers();
  const { calls } = stubShell(() => ({ state: "open", session: "w1" }));
  const session = startShellSession({ ...base, windows: true, hostKey: KEY }, events().sink);
  await tick();
  expect(calls[0]?.body).toEqual({ action: "open", windows: true, host_key: KEY, cols: 100, rows: 30 });
  expect(calls[1]?.body).toEqual({ action: "poll", windows: true, session: "w1" });
  session.close();
  const ubuntu = stubShell(() => ({ state: "open", session: "u1" }));
  const other = startShellSession({ ...base, hostKey: KEY }, events().sink);
  await tick(0);
  expect(ubuntu.calls[0]?.body).not.toHaveProperty("host_key");
  other.close();
});

it("sends input as hex in 4096-byte polls, refuses it before open and refuses an oversize paste whole", async () => {
  vi.useFakeTimers();
  const { calls } = stubShell((_call, index) =>
    index === 0 ? { state: "waiting", session: "s1" } : { state: "open", session: "s1" },
  );
  const session = startShellSession(base, events().sink);
  await tick(0);
  expect(session.sendBytes(Uint8Array.of(1))).toBe(false);
  await tick();
  expect(session.sendBytes(new Uint8Array(MAX_BUFFERED_INPUT + 1))).toBe(false);
  const text = new TextEncoder().encode("ls\r");
  expect(session.sendBytes(text)).toBe(true);
  expect(session.sendBytes(new Uint8Array(MAX_INPUT_BYTES + 5).fill(0x61))).toBe(true);
  await tick();
  expect(calls.at(-1)?.body.input).toBe(
    toHex(Uint8Array.of(...text, ...new Uint8Array(MAX_INPUT_BYTES - 3).fill(0x61))),
  );
  expect(String(calls.at(-1)?.body.input)).toHaveLength(MAX_INPUT_BYTES * 2);
  await tick();
  expect(calls.at(-1)?.body.input).toBe(toHex(new Uint8Array(8).fill(0x61)));
  await tick();
  expect(calls.at(-1)?.body).not.toHaveProperty("input");
  session.close();
});

it("sends a changed size once, clamped to the backend limits", async () => {
  vi.useFakeTimers();
  const { calls } = stubShell(() => ({ state: "open", session: "s1" }));
  const session = startShellSession(base, events().sink);
  await tick();
  expect(calls[1]?.body).not.toHaveProperty("cols");
  session.resize(2000, 90);
  await tick();
  expect(calls[2]?.body).toMatchObject({ cols: 512, rows: 90 });
  await tick();
  expect(calls[3]?.body).not.toHaveProperty("cols");
  session.close();
});

it("ends on a failed poll, drops its input without replay and releases the session", async () => {
  vi.useFakeTimers();
  const { calls } = stubShell((call, index) => {
    if (index === 2) throw new TypeError("network");
    return call.body.action === "close" ? { state: "closed" } : { state: "open", session: "s1" };
  });
  const seen = events();
  const session = startShellSession(base, seen.sink);
  await tick();
  expect(session.sendBytes(new TextEncoder().encode("rm -rf x\r"))).toBe(true);
  await tick();
  expect(calls[2]?.body.input).toBeDefined();
  expect(seen.statuses.at(-1)).toEqual(["closed", "The terminal connection was lost."]);
  expect(calls[3]?.body).toEqual({ action: "close", windows: false, session: "s1" });
  expect(calls[3]?.init.keepalive).toBe(true);
  expect(session.sendBytes(Uint8Array.of(1))).toBe(false);
  await tick(1000);
  expect(calls).toHaveLength(4);
  session.close();
  expect(calls).toHaveLength(4);
});

it("stops polling once the guest closes the session and does not send a close", async () => {
  vi.useFakeTimers();
  const { calls } = stubShell((_call, index) =>
    index === 1
      ? {
          state: "closed",
          session: "s1",
          output: toHex(Uint8Array.of(0x62, 0x79, 0x65)),
          message: "Shell exited",
        }
      : { state: "open", session: "s1" },
  );
  const seen = events();
  const session = startShellSession(base, seen.sink);
  await tick(1000);
  expect(calls).toHaveLength(2);
  expect(seen.received.map((bytes) => new TextDecoder().decode(bytes))).toEqual(["bye"]);
  expect(seen.statuses.at(-1)).toEqual(["closed", "Shell exited"]);
  session.close();
  expect(calls).toHaveLength(2);
});

it("aborts the in-flight poll on close and sends one keepalive close", async () => {
  vi.useFakeTimers();
  let signal: AbortSignal | undefined;
  const { calls } = stubShell((call) => {
    if (call.body.action === "poll") {
      signal = call.init.signal as AbortSignal;
      return new Promise((_resolve, reject) => {
        signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")));
      });
    }
    return call.body.action === "close" ? { state: "closed" } : { state: "open", session: "s1" };
  });
  const seen = events();
  const session = startShellSession(base, seen.sink);
  await tick();
  expect(calls.map((call) => call.body.action)).toEqual(["open", "poll"]);
  session.close();
  session.close();
  await tick(0);
  expect(signal?.aborted).toBe(true);
  expect(calls.map((call) => call.body.action)).toEqual(["open", "poll", "close"]);
  expect(calls[2]?.body.session).toBe("s1");
  expect(calls[2]?.init.keepalive).toBe(true);
  expect(seen.statuses.every(([status]) => status !== "closed")).toBe(true);
});

it("releases a session whose open response arrives after close", async () => {
  vi.useFakeTimers();
  let finish: (() => void) | undefined;
  const { calls } = stubShell((call) => {
    if (call.body.action !== "open") return { state: "closed" };
    return new Promise((resolve) => {
      finish = () => resolve({ state: "waiting", session: "late" });
    });
  });
  const seen = events();
  const session = startShellSession(base, seen.sink);
  session.close();
  await tick(0);
  expect(calls).toHaveLength(1);
  finish?.();
  await tick(0);
  expect(calls.map((call) => call.body.action)).toEqual(["open", "close"]);
  expect(calls[1]?.body.session).toBe("late");
  expect(seen.statuses).toEqual([]);
});

it("waits for the terminal to take output before the next poll", async () => {
  vi.useFakeTimers();
  const { calls } = stubShell(() => ({ state: "open", session: "s1", output: "41" }));
  let release: (() => void) | undefined;
  const session = startShellSession(base, {
    output: () =>
      new Promise<void>((resolve) => {
        release = resolve;
      }),
    status: () => undefined,
  });
  await tick(1000);
  expect(calls).toHaveLength(1);
  release?.();
  await tick();
  expect(calls).toHaveLength(2);
  session.close();
});
