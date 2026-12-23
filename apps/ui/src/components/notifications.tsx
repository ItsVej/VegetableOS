import { useEffect, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { decode } from "@/lib/passkey";
import { Icon } from "./shell";
import { Button } from "./ui/button";
async function subscriptionId(endpoint: string) {
  return Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(endpoint))),
    (b) => b.toString(16).padStart(2, "0"),
  ).join("");
}
const SUGGESTION_DISMISSED = "veg-notify-suggestion-dismissed";
/**
 * One quiet line where a first run ends: a device that can be notified and is not yet. It goes
 * away for good when dismissed, and is never shown where notifications cannot be turned on.
 */
export function NotifySuggestion() {
  const [show, setShow] = useState(false);
  useEffect(() => {
    let live = true;
    try {
      if (localStorage.getItem(SUGGESTION_DISMISSED) || !("serviceWorker" in navigator)) return;
    } catch {
      return;
    }
    void navigator.serviceWorker.ready
      .then((w) => w.pushManager?.getSubscription?.())
      .then((s) => {
        if (live && s === null) setShow(true);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  if (!show) return null;
  return (
    <aside className="notify-suggestion" aria-label="Notifications">
      <p>
        If your hub goes down, a notification on your phone is the only way you will hear about it.{" "}
        <a href="/settings/safety#notifications">Turn on notifications</a>
      </p>
      <Button
        variant="ghost"
        size="xs"
        onClick={() => {
          try {
            localStorage.setItem(SUGGESTION_DISMISSED, "1");
          } catch {
            // Without storage it is only gone until the next visit.
          }
          setShow(false);
        }}
      >
        Not now
      </Button>
    </aside>
  );
}
export function Notifications() {
  const [failures, setFailures] = useState(0);
  const [enabled, setEnabled] = useState(false);
  const [busy, setBusy] = useState(false);
  const [devices, setDevices] = useState<string[]>([]);
  const [status, setStatus] = useState("");
  useEffect(() => {
    let live = true;
    if ("serviceWorker" in navigator)
      void navigator.serviceWorker.ready
        .then((w) => w.pushManager.getSubscription?.())
        .then((s) => {
          if (live) setEnabled(!!s);
        })
        .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  async function load() {
    const data = (await request("GET", "/owner/push")) as {
      publicKey: string;
      devices: string[];
      deliveryFailures?: number;
    };
    setDevices(data.devices);
    setFailures(data.deliveryFailures ?? 0);
    return data;
  }
  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setStatus("");
    try {
      await action();
      await load();
      setStatus("Notification settings updated.");
    } catch (e) {
      setStatus(
        e instanceof ApiError && e.status === 503
          ? "Notification settings busy, retry shortly."
          : e instanceof ApiError && e.status === 403
            ? "Sign in with your passkey first."
            : e instanceof ApiError && e.status === 404
              ? "Notifications aren’t set up on this hub."
              : "Could not update notifications. Check browser permission and try again.",
      );
    } finally {
      setBusy(false);
    }
  }
  async function toggle() {
    if (!("serviceWorker" in navigator) || !("PushManager" in window)) throw new Error("Unsupported");
    const worker = await navigator.serviceWorker.ready;
    const old = await worker.pushManager.getSubscription?.();
    if (enabled && old) {
      await request("POST", "/owner/push/revoke", { id: await subscriptionId(old.endpoint) });
      await old.unsubscribe();
      setEnabled(false);
      return;
    }
    const permission = await Notification.requestPermission();
    if (permission !== "granted") throw new Error("Permission denied");
    const { publicKey } = await load();
    const sub =
      old ??
      (await worker.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: decode(publicKey),
      }));
    const json = sub.toJSON();
    await request("POST", "/owner/push", { endpoint: json.endpoint, keys: json.keys });
    setEnabled(true);
  }
  return (
    <section id="notifications" aria-label="Notifications" data-on={enabled}>
      <h2>Notifications</h2>
      <p>
        Canopy only knows what your hub tells it. If the hub goes down, a notification on your phone is the
        only way you will hear about it. Notifications contain no secrets.
      </p>
      {enabled && (
        <p className="notify-on">
          <Icon name="check" />
          This device gets notifications.
        </p>
      )}
      <Button variant={enabled ? "outline" : "default"} disabled={busy} onClick={() => void run(toggle)}>
        {enabled ? "Turn off for this device" : "Turn on notifications"}
      </Button>
      {failures > 0 && <p>{failures} notifications could not be delivered</p>}
      <details
        onToggle={(event) => {
          if (event.currentTarget.open) void run(load);
        }}
      >
        <summary>Devices</summary>
        <ul>
          {devices.map((id) => (
            <li key={id}>
              Device {id.slice(0, 8)}{" "}
              <Button
                variant="outline"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await request("POST", "/owner/push/revoke", { id });
                    if ("serviceWorker" in navigator) {
                      const worker = await navigator.serviceWorker.ready;
                      const sub = await worker.pushManager.getSubscription();
                      if (sub && (await subscriptionId(sub.endpoint)) === id) {
                        await sub.unsubscribe();
                        setEnabled(false);
                      }
                    }
                  })
                }
              >
                Revoke device {id.slice(0, 8)}
              </Button>
            </li>
          ))}
        </ul>
      </details>
      <p role="status">{status}</p>
    </section>
  );
}
