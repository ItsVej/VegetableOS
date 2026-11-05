import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";
import type { Configuration } from "./instructions";
import { sourceEdit } from "./workspace-skills";
import { Button } from "./ui/button";

export function WorkspaceAgents({ workspace }: { workspace: string }) {
  const id = useId();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["instructions"],
    queryFn: () => request("GET", "/owner/instructions") as Promise<Configuration>,
    refetchInterval: 60000,
  });
  const [draft, setDraft] = useState<Configuration | null>(null);
  const [status, setStatus] = useState("");
  const [saving, setSaving] = useState(false);
  const config = draft ?? query.data;
  const text = config?.workspace_agents?.[workspace] ?? "";
  async function save(clear = false) {
    if (!config) return;
    const workspace_agents = { ...config.workspace_agents };
    if (clear || !text) delete workspace_agents[workspace];
    const replacement = { ...config, workspace_agents };
    if (new TextEncoder().encode(workspace_agents[workspace] ?? "").length > 65536) {
      setStatus("Use at most 65536 bytes for workspace AGENTS.md.");
      return;
    }
    setSaving(true);
    try {
      await request("POST", "/owner/instructions", sourceEdit(replacement));
      setDraft(null);
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved. Running workspaces sync now; stopped workspaces apply on start.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not save AGENTS.md.");
    } finally {
      setSaving(false);
    }
  }
  return (
    <section aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`}>Workspace AGENTS.md</h3>
      <p>
        Built-in VegetableOS guidance comes first, then fleet AGENTS.md, then this optional workspace text.
        Saving needs no additional passkey approval.
      </p>
      {query.isError && <p role="alert">Could not load AGENTS.md.</p>}
      {config && (
        <fieldset disabled={saving}>
          <legend>Workspace instructions</legend>
          <label>
            Workspace AGENTS.md
            <textarea
              value={text}
              onChange={(e) =>
                setDraft({
                  ...config,
                  workspace_agents: { ...config.workspace_agents, [workspace]: e.target.value },
                })
              }
            />
          </label>
          <details>
            <summary>Fleet AGENTS.md (before workspace text)</summary>
            <pre className="whitespace-pre-wrap">{config.agents}</pre>
          </details>
          <details>
            <summary>Workspace instructions preview</summary>
            <pre className="whitespace-pre-wrap">{text}</pre>
          </details>
          <Button onClick={() => void save()}>Save workspace AGENTS.md</Button>
          <Button variant="outline" onClick={() => void save(true)}>
            Clear workspace AGENTS.md
          </Button>
          <Button
            variant="outline"
            onClick={async () => {
              setDraft(null);
              await query.refetch();
              setStatus("Reloaded saved AGENTS.md.");
            }}
          >
            Reload saved AGENTS.md
          </Button>
        </fieldset>
      )}
      <p role="status">{saving ? "Saving AGENTS.md…" : status}</p>
    </section>
  );
}
