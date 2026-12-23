import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/lib/api";
import type { Machine } from "./vegetables";

export function MachineReturn({ machine }: { machine: Machine | undefined }) {
  const client = useQueryClient();
  const [state, setState] = useState<"" | "busy" | "ready">("");
  const [problem, setProblem] = useState("");
  if (machine?.state !== "Wants to come back") return null;
  const { name, node } = machine;
  async function prepare() {
    setState("busy");
    setProblem("");
    try {
      await api.post("/owner/nodes/{node}/return", node);
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setState("ready");
    } catch (error) {
      setState("");
      setProblem(error instanceof Error ? error.message : "The hub could not prepare this. Try again.");
    }
  }
  return (
    <section className="drawer-approval-notice" aria-label={`Let ${name} back in`}>
      <div className="notice-body">
        <strong>{name} wants to come back</strong>
        <p>
          It was off for too long, or the hub no longer knows it. Its workspaces are still on its disk. If you
          removed it or do not recognise it, leave it.
        </p>
        <button
          type="button"
          className="notice-action"
          disabled={state === "busy"}
          onClick={() => void prepare()}
        >
          Let {name} back in
        </button>
        <p role="status">
          {state === "ready" && (
            <>
              Nothing has changed yet. <a href="/settings/approvals">Review in Approvals</a>
            </>
          )}
          {problem}
        </p>
      </div>
    </section>
  );
}
