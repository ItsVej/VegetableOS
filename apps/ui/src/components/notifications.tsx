import { useState } from "react";
import { ApiError, request } from "@/lib/api";
import { decode } from "@/lib/passkey";
import { Button } from "./ui/button";

export function Notifications() {
  const [status, setStatus] = useState("");
  const [devices, setDevices] = useState<string[]>([]);
  const [failures, setFailures] = useState(0);
  const [busy, setBusy] = useState(false);
  async function load() {
    const result = (await request("GET", "/owner/push")) as {
      publicKey: string;
      devices: string[];
      deliveryFailures: number;
    };
    setDevices(result.devices);
    setFailures(result.deliveryFailures ?? 0);
    return result;
  }
  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setStatus("");
    try {
      await action();
      await load();
      setStatus("Notification settings updated.");
    } catch (error) {
      setStatus(
        error instanceof ApiError && error.status === 503
          ? "Notification settings busy, retry shortly."
          : error instanceof ApiError && error.status === 404
            ? "Notifications aren’t set up on this hub."
            : "Sign in with your passkey first. Push also requires browser permission and an installed PWA on iOS.",
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <section aria-label="Notifications">
      <h3>Notifications</h3>
      <p>
        Enable after passkey sign-in. Notifications contain only a generic title and a link. Open Canopy to
        review the change before signing.
      </p>
      <div className="actions">
        <Button
          disabled={busy}
          onClick={() =>
            run(async () => {
              if (!("serviceWorker" in navigator) || !("PushManager" in window))
                throw new Error("Unsupported");
              // Permission is requested only from an explicit owner gesture.
              const permission = await Notification.requestPermission();
              if (permission !== "granted") throw new Error("Permission denied");
              const { publicKey } = await load();
              const worker = await navigator.serviceWorker.ready;
              const sub =
                (await worker.pushManager.getSubscription()) ??
                (await worker.pushManager.subscribe({
                  userVisibleOnly: true,
                  applicationServerKey: decode(publicKey),
                }));
              const json = sub.toJSON();
              await request("POST", "/owner/push", { endpoint: json.endpoint, keys: json.keys });
            })
          }
        >
          Enable notifications on this device
        </Button>
        <Button disabled={busy} variant="outline" onClick={() => run(load)}>
          List subscribed devices
        </Button>
      </div>
      {failures > 0 && <p className="muted">{failures} notifications could not be delivered</p>}
      <ul>
        {devices.map((id) => (
          <li key={id}>
            Device {id.slice(0, 8)}{" "}
            <Button
              disabled={busy}
              variant="outline"
              onClick={() =>
                run(async () => {
                  await request("POST", "/owner/push/revoke", { id });
                })
              }
            >
              Revoke device {id.slice(0, 8)}
            </Button>
          </li>
        ))}
      </ul>
      <p role="status">{status}</p>
    </section>
  );
}
