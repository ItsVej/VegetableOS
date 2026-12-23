import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { ApiError, request } from "@/lib/api";
import { useNow } from "@/lib/age";
import { setSent, startWorkQuery, useSent, waitingOn } from "@/lib/machines";
import { Button } from "./ui/button";

type Action = "start" | "stop";

/**
 * Start or stop a workspace, and follow it to its end. The hub lists what it is still waiting
 * on, so the wait is shown from any screen, after a reload, and after a proxy has given up on
 * the request that began it. What this browser sent is shared too, so every part of the page
 * agrees while a machine is too busy to answer.
 */
export function useWorkspaceAction(node: string, name: string, state?: string, kind?: "windows") {
  const listing = useQuery(startWorkQuery(node));
  const frozen = listing.data?.frozen === true;
  // A frosted machine starts and stops nothing: it refuses until it is thawed.
  const available = ["Running", "Stopped"].includes(state ?? "") && !frozen;
  const waiting = waitingOn(listing, name, state, useNow());
  const client = useQueryClient();
  const doing = useSent(node)[name];
  const sent = doing === "create" ? undefined : doing;
  // A failure stays until the next try.
  const [alert, setAlert] = useState("");
  // A success is news, not state: it goes by itself, and is not said of a workspace that a
  // frost, or anyone else, has since left otherwise.
  const [finished, setFinished] = useState<Action>();
  useEffect(() => {
    if (!finished) return;
    const timer = setTimeout(() => setFinished(undefined), 10_000);
    return () => clearTimeout(timer);
  }, [finished]);
  const news =
    finished && !frozen && state === (finished === "start" ? "Running" : "Stopped")
      ? `Workspace ${name} ${finished === "start" ? "started" : "stopped"}.`
      : "";
  // The wait whose outcome is still owed to the owner.
  const following = useRef<Action>(undefined);
  // What this browser sent, as last seen from this part of the page.
  const mine = useRef<Action>(undefined);
  // An outcome Canopy could not confirm. The machine may still get there.
  const doubted = useRef<Action>(undefined);
  const working = !!sent || !!waiting;
  // Frosted is the state to show, also of a workspace that was being started when the frost came.
  const busy = working && !frozen;
  const action: Action = sent ?? waiting ?? (state === "Running" ? "stop" : "start");

  useEffect(() => {
    if (waiting) following.current = waiting;
    if (sent) mine.current = sent;
    if (waiting || sent) {
      doubted.current = undefined;
      return;
    }
    const ended = following.current ?? mine.current ?? doubted.current;
    // What this browser sent is answered where it was sent; elsewhere only its success is news.
    const answered = !following.current;
    following.current = mine.current = undefined;
    if (!ended) return;
    const done = state === (ended === "start" ? "Running" : "Stopped");
    // A doubt is said once, and taken back when the machine gets there after all.
    if (!done && (answered || doubted.current)) return;
    doubted.current = done ? undefined : ended;
    setFinished(done ? ended : undefined);
    // Not done may be a failure, a hub that restarted and forgot the wait, or a wait that ran out.
    setAlert(
      done
        ? ""
        : `Canopy could not confirm that ${name} ${ended === "start" ? "started" : "stopped"}. Check its machine before trying again.`,
    );
  }, [waiting, sent, state, name]);

  /** Forced, a stop cuts the power instead of asking the workspace to shut down. */
  async function run(force = false) {
    if (working) return;
    const asked = force ? "stop" : action;
    let answered = false;
    const query = [kind === "windows" && "kind=windows", force && "force=true"].filter(Boolean).join("&");
    setSent(client, node, name, asked);
    setAlert("");
    setFinished(undefined);
    try {
      await request(
        "POST",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/${asked}${query ? `?${query}` : ""}`,
      );
      following.current = undefined;
      answered = true;
    } catch (error) {
      if (error instanceof ApiError && error.status < 500) {
        // 4xx carry the hub's closed message.
        following.current = undefined;
        setAlert(error.message);
      } else {
        // No answer (a proxy gives up long before a slow start ends). The machine's own report
        // settles it: still listed means still working, otherwise its state is the outcome.
        following.current = asked;
      }
    }
    const report = await listing.refetch();
    if (report.isError && following.current) {
      following.current = undefined;
      setAlert(
        `Workspace result unknown: it may still be ${asked === "start" ? "starting" : "stopping"}. Refresh in a minute before trying again.`,
      );
    }
    // Said once the machine's own report agrees, so the page never says "stopped" under "Stopping…".
    if (answered) setFinished(asked);
    setSent(client, node, name);
  }
  function turnOff() {
    const sure = window.confirm(
      `Turn off ${name} now? This cuts its power, and anything it has not yet saved is lost. Use it only when Stop does not work.`,
    );
    if (sure) void run(true);
  }
  const verb = busy ? (action === "start" ? "Starting" : "Stopping") : action === "start" ? "Start" : "Stop";
  return {
    action,
    available,
    busy,
    run: () => run(),
    turnOff,
    message: alert || news,
    failed: !!alert,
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
