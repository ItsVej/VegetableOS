import { useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";
import {
  type Configuration,
  DeliveryStatus,
  errorText,
  GLOBAL_INSTRUCTIONS_HREF,
  sourceEdit,
  useInstructions,
} from "./instructions";
import { Button } from "./ui/button";

/** Mirrors the guest composition in templates/ubuntu-26.04/fleet-instructions.py. */
export function composedInstructions(global: string, addition: string) {
  return `[VegetableOS built-in guidance]\n\n## Owner fleet instructions\n\n${global}${
    addition ? `\n\n## Owner workspace instructions\n\n${addition}` : ""
  }`;
}

export function WorkspaceAgents({
  workspace,
  node = workspace.split("/")[0],
  kind,
}: {
  workspace: string;
  node?: string;
  kind?: "windows" | undefined;
}) {
  const id = useId();
  const client = useQueryClient();
  const query = useInstructions();
  const [draft, setDraft] = useState<Configuration | null>(null);
  const [status, setStatus] = useState("");
  const [saving, setSaving] = useState(false);
  const config = draft ?? query.data;
  const text = config?.workspace_agents?.[workspace] ?? "";
  async function save(clear = false) {
    if (!config) return;
    const workspace_agents = { ...config.workspace_agents };
    if (clear || !text) delete workspace_agents[workspace];
    if (new TextEncoder().encode(workspace_agents[workspace] ?? "").length > 65536) {
      setStatus("Use at most 65536 bytes for this workspace’s instructions.");
      return;
    }
    setSaving(true);
    try {
      await request("POST", "/owner/instructions", sourceEdit({ ...config, workspace_agents }));
      setDraft(null);
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved on the hub. Delivery to this machine is shown below.");
    } catch (error) {
      setStatus(errorText(error, "Could not save workspace instructions."));
    } finally {
      setSaving(false);
    }
  }
  return (
    <section aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>Instructions</h2>
      <p>
        Agents here read the <a href={GLOBAL_INSTRUCTIONS_HREF}>Global instructions</a> for every workspace,
        then this workspace’s optional addition. AGENTS.md and CLAUDE.md files in your repositories are left
        untouched. Saving needs no passkey.
      </p>
      <a className="rail-link" href={GLOBAL_INSTRUCTIONS_HREF}>
        Edit Global instructions
      </a>
      {query.isError && <p role="alert">Could not load instructions.</p>}
      {config && (
        <fieldset disabled={saving}>
          <legend>Workspace instructions</legend>
          <label>
            Addition for this workspace (optional)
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
            <summary>What agents in this workspace read</summary>
            <pre className="whitespace-pre-wrap">
              {kind === "windows"
                ? config.agents + (text ? `\n\n## Owner workspace instructions\n\n${text}` : "")
                : composedInstructions(config.agents, text)}
            </pre>
          </details>
          <Button onClick={() => void save()}>Save workspace instructions</Button>
          <Button variant="outline" onClick={() => void save(true)}>
            Clear workspace addition
          </Button>
          {draft && (
            <Button
              variant="outline"
              onClick={() => {
                setDraft(null);
                setStatus("Unsaved changes discarded.");
              }}
            >
              Discard unsaved changes
            </Button>
          )}
        </fieldset>
      )}
      <p role="status">{saving ? "Saving instructions…" : status}</p>
      {query.data && <DeliveryStatus config={query.data} node={node} />}
    </section>
  );
}
