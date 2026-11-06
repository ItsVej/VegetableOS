import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

it("shows generic text, validates links, and clicks only navigate", async () => {
  const handlers = new Map<string, (event: unknown) => void>();
  const showNotification = vi.fn();
  const openWindow = vi.fn();
  runInNewContext(readFileSync("public/sw.js", "utf8"), {
    self: {
      location: { origin: "https://owner.example" },
      registration: { showNotification },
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
  for (const bad of ["https://evil.test", "/owner/panic", "/#approvals-SECRET", `${url}?secret=x`]) {
    handlers.get("push")?.({ data: { json: () => ({ url: bad }) }, waitUntil: wait });
    await done;
    handlers.get("notificationclick")?.({ notification: { close: vi.fn(), data: { url: bad } }, waitUntil });
  }
  expect(showNotification).toHaveBeenCalledTimes(2);
  expect(openWindow).not.toHaveBeenCalled();
  handlers.get("notificationclick")?.({ notification: { close: vi.fn(), data: { url } }, waitUntil });
  expect(openWindow).toHaveBeenCalledWith(`https://owner.example${url}`);
});
