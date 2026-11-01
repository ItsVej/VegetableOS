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
