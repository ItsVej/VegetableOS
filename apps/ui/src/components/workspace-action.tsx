import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { startWorkQuery } from "@/lib/machines";
import { Button } from "./ui/button";

type Action = "start" | "stop";

/**
 * Start or stop a workspace, and follow it to its end. The hub lists what it is still waiting
 * on, so the wait is shown from any screen, after a reload, and after a proxy has given up on
 * the request that began it.
 */
export function useWorkspaceAction(node: string, name: string, state?: string, kind?: "windows") {
  const client = useQueryClient();
  const listing = useQuery(startWorkQuery(node));
  const waiting = listing.data?.operations?.find((operation) => operation.workspace === name)?.action;
  const [sent, setSent] = useState<Action>();
  const [message, setMessage] = useState("");
  const [failed, setFailed] = useState(false);
  // The wait whose outcome is still owed to the owner.
  const following = useRef<Action>(undefined);
  const available = ["Running", "Stopped"].includes(state ?? "");
  const busy = !!sent || !!waiting;
  const action: Action = sent ?? waiting ?? (state === "Running" ? "stop" : "start");

  useEffect(() => {
    if (waiting) following.current = waiting;
    if (waiting || sent || !following.current) return;
    const ended = following.current;
    following.current = undefined;
    const done = state === (ended === "start" ? "Running" : "Stopped");
    setFailed(!done);
    setMessage(
      done
        ? `Workspace ${name} ${ended === "start" ? "started" : "stopped"}.`
        : `${name} did not ${ended}. Check its machine before trying again.`,
    );
  }, [waiting, sent, state, name]);

  async function run() {
    if (busy) return;
    const asked = action;
    setSent(asked);
    setMessage("");
    setFailed(false);
    try {
      await request(
        "POST",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/${asked}${kind === "windows" ? "?kind=windows" : ""}`,
      );
      following.current = undefined;
      setMessage(`Workspace ${name} ${asked === "start" ? "started" : "stopped"}.`);
    } catch (error) {
      if (error instanceof ApiError && error.status < 500) {
        // 4xx carry the hub's closed message.
        following.current = undefined;
        setFailed(true);
        setMessage(error.message);
      } else {
        // No answer (a proxy gives up long before a slow start ends). The machine's own report
        // settles it: still listed means still working, otherwise its state is the outcome.
        following.current = asked;
      }
    }
    await client.invalidateQueries({ queryKey: ["tasks"] });
    const report = await listing.refetch();
    if (report.isError && following.current) {
      following.current = undefined;
      setFailed(true);
      setMessage(
        `Workspace result unknown: it may still be ${asked === "start" ? "starting" : "stopping"}. Refresh in a minute before trying again.`,
      );
    }
    setSent(undefined);
  }
  const verb = busy ? (action === "start" ? "Starting" : "Stopping") : action === "start" ? "Start" : "Stop";
  return {
    action,
    available,
    busy,
    run,
    message,
    failed,
    label: busy ? `${verb}…` : verb,
    accessibleLabel: `${verb} workspace ${name}`,
  };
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
