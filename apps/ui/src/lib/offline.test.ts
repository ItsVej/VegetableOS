import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

it("never intercepts API, POST, cross-origin or query responses", () => {
  const handlers = new Map<string, (event: unknown) => void>();
  runInNewContext(readFileSync("public/sw.js", "utf8"), {
    self: {
      location: { origin: "https://owner.example" },
      addEventListener: (name: string, handler: (event: unknown) => void) => handlers.set(name, handler),
    },
    URL,
  });
  for (const [url, method] of [
    ["https://owner.example/owner/approvals", "GET"],
    ["https://owner.example/owner/panic", "POST"],
    ["https://guest.example/", "GET"],
    ["https://owner.example/?secret=x", "GET"],
  ]) {
    const respondWith = vi.fn();
    handlers.get("fetch")?.({ request: { url, method, mode: "navigate" }, respondWith });
    expect(respondWith).not.toHaveBeenCalled();
  }
});

it("opens the cached shell when a proxy answers for a hub that is off", async () => {
  const handlers = new Map<string, (event: unknown) => void>();
  const shell = { status: 200 };
  const fetch = vi.fn();
  runInNewContext(readFileSync("public/sw.js", "utf8"), {
    self: {
      location: { origin: "https://owner.example" },
      addEventListener: (name: string, handler: (event: unknown) => void) => handlers.set(name, handler),
    },
    caches: { match: async (key: string) => (key === "/index.html" ? shell : undefined) },
    fetch,
    URL,
  });
  const open = async (request: { url: string; mode: string }) => {
    let answer: Promise<unknown> | undefined;
    handlers.get("fetch")?.({
      request: { method: "GET", ...request },
      respondWith: (response: Promise<unknown>) => {
        answer = response;
      },
    });
    return answer;
  };
  const page = { url: "https://owner.example/workspaces", mode: "navigate" };
  for (const status of [502, 503, 530]) {
    fetch.mockResolvedValueOnce({ status });
    expect(await open(page)).toBe(shell);
  }
  // The hub's own answers reach the owner, an error from the hub itself included.
  for (const status of [200, 404, 500]) {
    const response = { status };
    fetch.mockResolvedValueOnce(response);
    expect(await open(page)).toBe(response);
  }
  fetch.mockRejectedValueOnce(new Error("offline"));
  expect(await open(page)).toBe(shell);
  // Only a page gets the shell: nothing else is answered here, an owner API least of all.
  fetch.mockClear();
  expect(await open({ url: "https://owner.example/owner/approvals", mode: "navigate" })).toBeUndefined();
  expect(await open({ url: "https://owner.example/metrics", mode: "cors" })).toBeUndefined();
  expect(fetch).not.toHaveBeenCalled();
});
