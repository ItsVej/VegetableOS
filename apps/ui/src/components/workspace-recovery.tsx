import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { errorText } from "./instructions";
import { Button } from "./ui/button";

type Snapshots = {
  scope: string;
  snapshots: { name: string; kind: string; created: number; expires: number }[];
};
const kinds: Record<string, string> = {
  clean: "Clean checkpoint",
  crash: "Automatic checkpoint",
  tenant: "Checkpoint",
  change: "Before a system change",
};

/** Checkpoints and restore, through the node's existing snapshot journal and restore approval. */
export function WorkspaceRecovery({ node, workspace }: { node: string; workspace: string }) {
  const client = useQueryClient();
  const base = `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}`;
  const list = useQuery({
    queryKey: ["snapshots", node, workspace],
    queryFn: () => request("GET", `${base}/snapshots`) as Promise<Snapshots>,
    retry: false,
  });
  const [busy, setBusy] = useState("");
  const [status, setStatus] = useState("");
  const [review, setReview] = useState(false);
  async function run(action: string, body?: unknown) {
    setBusy(action);
    setStatus("");
    setReview(false);
    try {
      if (action === "checkpoint") {
        await request("POST", `${base}/checkpoint`);
        setStatus("Checkpoint saved.");
      } else {
        await request("POST", `${base}/restore`, body);
        await client.invalidateQueries({ queryKey: ["approvals"] });
        setReview(true);
        setStatus("Restore is ready for your passkey in Approvals.");
      }
    } catch (error) {
      setStatus(errorText(error, "This machine could not do that. Check it and try again."));
    } finally {
      await client.invalidateQueries({ queryKey: ["snapshots", node, workspace] });
      setBusy("");
    }
  }
  const snapshots = list.data?.snapshots;
  return (
    <div>
      <p className="help">
        Restore brings back this workspace’s local disks only. It cannot undo pushes, messages or spend.
      </p>
      <Button variant="outline" disabled={Boolean(busy)} onClick={() => void run("checkpoint")}>
        {busy === "checkpoint" ? "Saving checkpoint…" : "Save a checkpoint now"}
      </Button>
      {list.isPending && <p role="status">Checking checkpoints…</p>}
      {list.isError && (
        <p role="alert">
          Checkpoints unavailable. Update this machine if it is on an older release, or try again when it
          returns.
        </p>
      )}
      {Array.isArray(snapshots) &&
        (snapshots.length ? (
          <ul className="recovery-list" aria-label="Checkpoints">
            {snapshots.map((s) => (
              <li key={s.name}>
                <span>
                  <strong>{kinds[s.kind] ?? "Checkpoint"}</strong>{" "}
                  <time dateTime={new Date(s.created * 1000).toISOString()}>
                    {new Date(s.created * 1000).toLocaleString()}
                  </time>
                </span>
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={`Restore checkpoint from ${new Date(s.created * 1000).toLocaleString()}`}
                  disabled={Boolean(busy)}
                  onClick={() => void run(`restore:${s.name}`, { snapshot: s.name })}
                >
                  Restore…
                </Button>
              </li>
            ))}
          </ul>
        ) : (
          <p>No checkpoints yet.</p>
        ))}
      <p role="status">
        {status}
        {review && (
          <>
            {" "}
            <a href="/settings/approvals">Review in Approvals</a>
          </>
        )}
      </p>
    </div>
  );
}
