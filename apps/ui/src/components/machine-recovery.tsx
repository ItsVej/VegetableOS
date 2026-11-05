import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/lib/api";
import { Button } from "./ui/button";
import { Panic } from "./panic";
export function MachineRecovery({ node, name }: { node: string; name?: string }) {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const paused = useQuery({
    queryKey: ["paused-tasks", node],
    queryFn: () => api.get("/owner/nodes/{node}/paused-tasks", node),
    retry: false,
  });
  async function prepare(task?: string) {
    setBusy(true);
    setStatus("");
    try {
      if (task) await api.post("/owner/nodes/{node}/tasks/{task}/clear-pause", node, task);
      else await api.post("/owner/nodes/{node}/thaw", node);
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setStatus("Ready to review in Approvals. Your passkey is required.");
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section aria-label="Machine recovery">
      <h3>Recovery</h3>
      <p>Thaw and clearing a pause need your passkey. Frost stops work immediately.</p>
      <div className="actions">
        <Button disabled={busy} onClick={() => void prepare()}>
          Prepare thaw
        </Button>
        <Panic
          node={node}
          machineName={name ?? node}
          run={() => api.post("/owner/nodes/{node}/panic", node)}
        />
      </div>
      {paused.error && <p role="alert">Paused work is unavailable. Try again when the machine returns.</p>}
      {Array.isArray(paused.data) &&
        paused.data
          .filter((t): t is string => typeof t === "string")
          .map((task) => (
            <div className="actions" key={task}>
              <span>{task} — paused</span>
              <Button disabled={busy} onClick={() => void prepare(task)}>
                Prepare clear pause for {task}
              </Button>
            </div>
          ))}
      <p role="status">{status}</p>
      {status.startsWith("Ready") && <a href="/settings/approvals">Review in Approvals</a>}
    </section>
  );
}
