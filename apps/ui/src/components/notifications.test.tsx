import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Notifications } from "./notifications";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
it("registers only after the authenticated key response and permits revocation", async () => {
  vi.stubGlobal("PushManager", class {});
  vi.stubGlobal("Notification", { requestPermission: vi.fn().mockResolvedValue("granted") });
  const subscribe = vi.fn().mockResolvedValue({
    toJSON: () => ({
      endpoint: "https://fcm.googleapis.com/test",
      keys: { p256dh: "PUBLIC", auth: "AUTH" },
    }),
  });
  vi.stubGlobal("navigator", {
    serviceWorker: {
      ready: Promise.resolve({ pushManager: { getSubscription: async () => null, subscribe } }),
    },
  });
  const fetch = vi.fn().mockResolvedValue({
    ok: true,
    json: async () => ({ publicKey: "AQ", devices: ["abcd1234"], deliveryFailures: 7 }),
  });
  vi.stubGlobal("fetch", fetch);
  render(<Notifications />);
  fireEvent.click(screen.getByRole("button", { name: "Turn on notifications" }));
  await waitFor(() =>
    expect(subscribe).toHaveBeenCalledWith({
      userVisibleOnly: true,
      applicationServerKey: new Uint8Array([1]),
    }),
  );
  await screen.findByText("Notification settings updated.");
  // On is said in words and the same button now turns it off; off offers the one way to turn it on.
  expect(screen.getByText("This device gets notifications.")).toBeVisible();
  expect(screen.getByRole("button", { name: "Turn off for this device" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Turn on notifications" })).toBeNull();
  expect(screen.getByText("7 notifications could not be delivered")).toBeVisible();
  expect(fetch).toHaveBeenCalledWith(
    "/owner/push",
    expect.objectContaining({
      method: "POST",
      credentials: "same-origin",
      body: JSON.stringify({
        endpoint: "https://fcm.googleapis.com/test",
        keys: { p256dh: "PUBLIC", auth: "AUTH" },
      }),
    }),
  );
  fireEvent.click(screen.getByText("Devices"));
  fireEvent.click(screen.getByRole("button", { name: /Revoke device/ }));
  await waitFor(() =>
    expect(fetch).toHaveBeenCalledWith(
      "/owner/push/revoke",
      expect.objectContaining({ method: "POST", body: JSON.stringify({ id: "abcd1234" }) }),
    ),
  );
});
it("marks this browser among the devices, so a lost one can be told apart", async () => {
  const endpoint = "https://push.example/this-browser";
  const own = Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(endpoint))),
    (b) => b.toString(16).padStart(2, "0"),
  ).join("");
  vi.stubGlobal("navigator", {
    serviceWorker: {
      ready: Promise.resolve({ pushManager: { getSubscription: async () => ({ endpoint }) } }),
    },
  });
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValue({ ok: true, json: async () => ({ publicKey: "AQ", devices: ["ffff0000", own] }) }),
  );
  render(<Notifications />);
  fireEvent.click(screen.getByText("Devices"));
  const mine = await screen.findByText(`Device ${own.slice(0, 8)} (this device)`, { exact: false });
  expect(mine.tagName).toBe("LI");
  expect(screen.getByText(/Device ffff0000/).textContent).not.toContain("this device");
});
it("does not subscribe without an owner session", async () => {
  vi.stubGlobal("PushManager", class {});
  vi.stubGlobal("Notification", { requestPermission: async () => "granted" });
  const subscribe = vi.fn();
  vi.stubGlobal("navigator", { serviceWorker: { ready: Promise.resolve({ pushManager: { subscribe } }) } });
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 403, text: async () => "" }));
  render(<Notifications />);
  fireEvent.click(screen.getByRole("button", { name: "Turn on notifications" }));
  await screen.findByText(/Sign in with your passkey first/);
  expect(subscribe).not.toHaveBeenCalled();
});

it("claims no change when the device list is only looked at, and says when it is empty", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({ ok: true, json: async () => ({ publicKey: "AQ", devices: [] }) }),
  );
  render(<Notifications />);
  // Not known before the hub has answered.
  expect(screen.queryByText("No device gets notifications yet.")).toBeNull();
  fireEvent.click(screen.getByText("Devices"));
  expect(await screen.findByText("No device gets notifications yet.")).toBeInTheDocument();
  expect(screen.queryByText("Notification settings updated.")).toBeNull();
});

it("shows busy retry on 503", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 503 }));
  render(<Notifications />);
  fireEvent.click(screen.getByText("Devices"));
  await screen.findByText("Notification settings busy, retry shortly.");
  expect(screen.queryByText(/Sign in with your passkey first/)).not.toBeInTheDocument();
});

it("says plainly when notifications are not set up on this hub", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: false, status: 404 }));
  render(<Notifications />);
  fireEvent.click(screen.getByText("Devices"));
  await screen.findByText("Notifications aren’t set up on this hub.");
  expect(screen.queryByText(/Sign in with your passkey first/)).not.toBeInTheDocument();
});
