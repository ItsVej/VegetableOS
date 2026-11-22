import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ApiError, request } from "@/lib/api";
import { Button } from "./ui/button";

export function useWorkspaceAction(node: string, name: string, state?: string, kind?: "windows") {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [failed, setFailed] = useState(false);
  const action = state === "Running" ? "stop" : "start";
  const available = ["Running", "Stopped"].includes(state ?? "");
  async function run() {
    if (busy) return;
    setBusy(true);
    setMessage("");
    setFailed(false);
    try {
      await request(
        "POST",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/${action}${kind === "windows" ? "?kind=windows" : ""}`,
      );
      setMessage(`Workspace ${name} ${action === "start" ? "started" : "stopped"}.`);
    } catch (error) {
      setFailed(true);
      // 4xx carry the hub's closed message; anything else (including Cloudflare timeouts while a
      // slow start continues) leaves the result unknown.
      setMessage(
        error instanceof ApiError && error.status < 500
          ? error.message
          : `Workspace result unknown: it may still be ${action === "start" ? "starting" : "stopping"}. Refresh in a minute before trying again.`,
      );
    } finally {
      await client.invalidateQueries({ queryKey: ["start-work", node] });
      await client.invalidateQueries({ queryKey: ["tasks"] });
      setBusy(false);
    }
  }
  const label = busy
    ? action === "start"
      ? "Starting…"
      : "Stopping…"
    : action === "start"
      ? "Start"
      : "Stop";
  const accessibleLabel = `${busy ? (action === "start" ? "Starting" : "Stopping") : action === "start" ? "Start" : "Stop"} workspace ${name}`;
  return { action, available, busy, run, message, failed, label, accessibleLabel };
}

export function ActionMessages({ message, failed }: { message: string; failed: boolean }) {
  return (
    <>
      <p className="empty:m-0 empty:p-0" role="alert">
        {failed ? message : ""}
      </p>
      <p className="empty:m-0 empty:p-0" role="status">
        {!failed ? message : ""}
      </p>
    </>
  );
}

export function WorkspaceAction({
  node,
  name,
  state,
  kind,
  variant = "outline",
  size = "sm",
}: {
  node: string;
  name: string;
  state?: string;
  kind?: "windows";
  variant?: "outline" | "default";
  size?: "sm" | "default";
}) {
  const action = useWorkspaceAction(node, name, state, kind);
  return (
    <>
      <Button
        type="button"
        variant={variant}
        size={size}
        aria-label={action.accessibleLabel}
        aria-busy={action.busy}
        disabled={action.busy || !action.available}
        onClick={() => void action.run()}
      >
        {action.label}
      </Button>
      <ActionMessages message={action.message} failed={action.failed} />
    </>
  );
}
