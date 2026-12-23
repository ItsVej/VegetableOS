import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/lib/api";
import { Button } from "./ui/button";
import type { Machine } from "./vegetables";

export function MachineRemove({ machine }: { machine: Machine | undefined }) {
  const client = useQueryClient();
  const [state, setState] = useState<"" | "busy" | "ready" | "failed">("");
  if (!machine || machine.role === "hub" || !machine.member) return null;
  const { name, node } = machine;
  async function prepare() {
    setState("busy");
    try {
      await api.post("/owner/nodes/{node}/remove", node);
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setState("ready");
    } catch {
      setState("failed");
    }
  }
  return (
    <section aria-label={`Remove ${name}`}>
      <h3>Sold, broken or not needed any more?</h3>
      <Button variant="outline" disabled={state === "busy"} onClick={() => void prepare()}>
        Remove {name} from the fleet
      </Button>
      <p role="status">
        {state === "ready" && (
          <>
            Nothing has changed yet. <a href="/settings/approvals">Review in Approvals</a>
          </>
        )}
        {state === "failed" && "The hub could not prepare this. Reload Canopy and try again."}
      </p>
    </section>
  );
}
