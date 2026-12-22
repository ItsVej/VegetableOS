import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

it("shows generic text, validates links, and clicks only navigate", async () => {
  const handlers = new Map<string, (event: unknown) => void>();
  const showNotification = vi.fn();
  const openWindow = vi.fn();
  const getNotifications = vi.fn(async () => [] as { data: { hub: string } }[]);
  runInNewContext(readFileSync("public/sw.js", "utf8"), {
    self: {
      location: { origin: "https://owner.example" },
      registration: { showNotification, getNotifications },
      clients: { openWindow },
      addEventListener: (name: string, handler: (event: unknown) => void) => handlers.set(name, handler),
    },
    URL,
  });
  const url = `/#approvals-${"ab".repeat(32)}`;
  const waitUntil = async (promise: Promise<unknown>) => {
    await promise;
  };
  let done = Promise.resolve();
  const wait = (p: Promise<void>) => {
    done = p;
  };
  handlers.get("push")?.({
    data: { json: () => ({ title: "SECRET", body: "TOKEN", url }) },
    waitUntil: wait,
  });
  await done;
  expect(showNotification).toHaveBeenCalledWith("Approval needs attention", {
    data: { url },
    icon: "/icon.svg",
  });
  handlers.get("push")?.({ data: { json: () => ({ title: "SECRET", url: "/#alert-42" }) }, waitUntil: wait });
  await done;
  expect(showNotification).toHaveBeenLastCalledWith("Fleet needs attention", {
    data: { url: "/#alert-42" },
    icon: "/icon.svg",
  });
  // The first report of a state makes a sound; the same report from another machine does not.
  for (const [hub, shown, renotify] of [
    ["down", [], true],
    ["down", [{ data: { hub: "down" } }], false],
    ["back", [{ data: { hub: "down" } }], true],
    ["down", [{ data: { hub: "back" } }], true],
  ] as const) {
    getNotifications.mockResolvedValue([...shown]);
    handlers.get("push")?.({
      data: { json: () => ({ title: "SECRET", url: "/#monitoring", hub }) },
      waitUntil: wait,
    });
    await done;
    expect(showNotification).toHaveBeenLastCalledWith(
      hub === "down" ? "Your hub is not answering" : "Your hub is back",
      expect.objectContaining({ tag: "hub", renotify, data: { url: "/#monitoring", hub } }),
    );
  }
  for (const bad of ["https://evil.test", "/owner/panic", "/#approvals-SECRET", `${url}?secret=x`]) {
    handlers.get("push")?.({ data: { json: () => ({ url: bad }) }, waitUntil: wait });
    await done;
    // Never silent, never the sender's destination.
    expect(showNotification).toHaveBeenLastCalledWith("Fleet needs attention", {
      data: { url: "/#monitoring" },
      icon: "/icon.svg",
    });
    handlers.get("notificationclick")?.({ notification: { close: vi.fn(), data: { url: bad } }, waitUntil });
  }
  expect(openWindow).not.toHaveBeenCalled();
  handlers.get("notificationclick")?.({ notification: { close: vi.fn(), data: { url } }, waitUntil });
  expect(openWindow).toHaveBeenCalledWith(`https://owner.example${url}`);
});
