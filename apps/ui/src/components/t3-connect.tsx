import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { errorText } from "./instructions";
import { Button } from "./ui/button";

/** Workspace permission to run the T3 Connect tunnel. Signing in is a separate step (T3Login). */
export function T3Connect({
  node,
  workspace,
  enabled,
}: {
  node: string;
  workspace: string;
  enabled: boolean;
}) {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [review, setReview] = useState(false);
  async function toggle() {
    setBusy(true);
    setReview(false);
    setMessage("");
    try {
      const result = (await request("POST", `/owner/nodes/${encodeURIComponent(node)}/t3-connect`, {
        workspace,
        enabled: !enabled,
      })) as { operation?: unknown } | null;
      // Older machines still return a passkey approval; newer ones apply the owner's choice directly.
      if (result && typeof result === "object" && "operation" in result) {
        await client.invalidateQueries({ queryKey: ["approvals"] });
        setReview(true);
        setMessage("Approve this change with your passkey. It stops the workspace; start it afterwards.");
      } else {
        await client.invalidateQueries({ queryKey: ["start-work", node] });
        setMessage(
          enabled
            ? "T3 Connect turned off. The workspace is stopped."
            : "T3 Connect allowed. Start the workspace, then sign in below.",
        );
      }
    } catch (error) {
      setMessage(`T3 Connect was not changed: ${errorText(error, "the machine refused.")}`);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="t3-connect">
      <div className="settings-row">
        <div>
          <strong>{enabled ? "Allowed" : "Not allowed"}</strong>
          <p>
            {enabled
              ? "This workspace may run the T3 Connect tunnel. Use a dedicated T3 account for the fleet."
              : "Allow T3 Connect to reach this workspace from T3 Code and T3 mobile with your T3 account."}
          </p>
        </div>
        <Button
          type="button"
          variant={enabled ? "ghost" : "outline"}
          disabled={busy}
          onClick={() => void toggle()}
        >
          {busy ? "Saving…" : enabled ? "Turn off T3 Connect" : "Allow T3 Connect"}
        </Button>
      </div>
      {message && (
        <p role="status" className="help">
          {message}
          {review && (
            <>
              {" "}
              <a href="/approvals" className="inline-link">
                Review in Approvals
              </a>
            </>
          )}
        </p>
      )}
    </div>
  );
}
