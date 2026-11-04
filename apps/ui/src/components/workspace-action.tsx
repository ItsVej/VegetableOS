import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ApiError, request } from "@/lib/api";
import { Button } from "./ui/button";

export function WorkspaceAction({ node, name, state }: { node: string; name: string; state?: string }) {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [failed, setFailed] = useState(false);
  const action = state === "Running" ? "stop" : "start";
  async function run() {
    setBusy(true);
    setMessage("");
    setFailed(false);
    try {
      await request(
        "POST",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/${action}`,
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
  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-label={`${busy ? (action === "start" ? "Starting" : "Stopping") : action === "start" ? "Start" : "Stop"} workspace ${name}`}
        aria-busy={busy}
        disabled={busy || !["Running", "Stopped"].includes(state ?? "")}
        onClick={() => void run()}
      >
        {busy ? (action === "start" ? "Starting…" : "Stopping…") : action === "start" ? "Start" : "Stop"}
      </Button>
      <p className="empty:m-0 empty:p-0" role="alert">
        {failed ? message : ""}
      </p>
      <p className="empty:m-0 empty:p-0" role="status">
        {!failed ? message : ""}
      </p>
    </>
  );
}
