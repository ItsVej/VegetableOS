import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { useMachineNames } from "./vegetables";
import { Button } from "./ui/button";
export type Skill = {
  name: string;
  repo: string;
  subpath: string;
  commit: string;
  enabled: boolean;
  workspaces?: string[] | null | undefined;
  excluded_workspaces?: string[] | undefined;
};
type Delivery = { revision?: string; status?: string; error?: string };
export type Configuration = {
  agents: string;
  workspace_agents?: Record<string, string>;
  /** Retained owner MCP data; Canopy no longer edits it but always sends it back unchanged. */
  workspace_mcp?: Record<string, unknown>;
  skills: Skill[];
  machines: Record<string, Delivery>;
  revision: string;
  store_error?: string | null;
};
export function sourceEdit(config: Configuration) {
  return {
    agents: config.agents,
    ...(config.workspace_mcp === undefined ? {} : { workspace_mcp: config.workspace_mcp }),
    revision: config.revision,
    ...(config.workspace_agents === undefined ? {} : { workspace_agents: config.workspace_agents }),
    skills: config.skills.map(
      ({ name, repo, subpath, commit, enabled, workspaces, excluded_workspaces }) => ({
        name,
        repo,
        subpath,
        commit,
        enabled,
        ...(workspaces === undefined ? {} : { workspaces }),
        ...(excluded_workspaces === undefined ? {} : { excluded_workspaces }),
      }),
    ),
  };
}
export const GLOBAL_INSTRUCTIONS_HREF = "/settings/agent-defaults";
export function getAddSkillDisabledReason(
  skill: { name: string; repo: string; commit: string },
  existingNames: string[],
): string | null {
  const trimmedName = skill.name.trim();
  if (!trimmedName) return "Enter a folder name.";
  if (!/^[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}$/.test(skill.name)) {
    return "Folder name must be 1–64 characters (alphanumeric, dashes, underscores, dots, starting without a dot).";
  }
  if (existingNames.includes(skill.name)) {
    return `Skill "${skill.name}" already exists in the list.`;
  }
  if (!skill.repo.trim()) return "Enter a repository URL.";
  // An empty commit means "latest": the hub pins the current commit when you save.
  if (skill.commit && !/^[a-f0-9]{40}$/.test(skill.commit)) {
    return "Leave the commit empty for the latest version, or enter a full 40-character lowercase commit SHA.";
  }
  return null;
}
/** Saved on the hub is not the same as installed: report each machine's acknowledgement. */
export function deliveryText(result: Delivery, revision: string) {
  if (result.error) return `Not delivered yet: ${result.error}. Retrying automatically.`;
  if (result.revision !== revision)
    return "Waiting for this machine. Offline machines catch up when they reconnect.";
  return result.status?.includes("warnings")
    ? "Delivered with warnings. Check the workspace’s agent configuration."
    : "Delivered to running workspaces. Stopped workspaces get it when they start.";
}
export function DeliveryStatus({ config, node }: { config: Configuration; node?: string | undefined }) {
  const machineName = useMachineNames();
  const rows = Object.entries(config.machines ?? {})
    .filter(([id]) => !node || id === node)
    .map(([id, result]) => [id, deliveryText(result, config.revision)] as const);
  // The hub sends nothing until something is saved, so there is no delivery to wait for.
  const saved =
    config.agents ||
    config.skills.length ||
    Object.keys(config.workspace_agents ?? {}).length ||
    Object.keys(config.workspace_mcp ?? {}).length;
  if (!saved && !Object.values(config.machines ?? {}).some((result) => result.revision || result.error))
    return null;
  // When every machine says the same, it is said once.
  const same = rows.length > 1 && rows.every(([, text]) => text === rows[0]?.[1]);
  return (
    <div className="delivery-status">
      <h3>Delivery</h3>
      {same ? (
        <p>
          <strong>All {rows.length} machines</strong>: {rows[0]?.[1]}
        </p>
      ) : rows.length ? (
        <ul>
          {rows.map(([id, text]) => (
            <li key={id}>
              <strong>{machineName(id)}</strong>: {text}
            </li>
          ))}
        </ul>
      ) : (
        <p className="help">No machine has reported this revision yet.</p>
      )}
    </div>
  );
}
export function useInstructions() {
  return useQuery({
    queryKey: ["instructions"],
    queryFn: async () => {
      const value = (await request("GET", "/owner/instructions")) as Configuration;
      if (!value || typeof value.agents !== "string" || !Array.isArray(value.skills))
        throw new Error("Instructions unavailable");
      return value;
    },
    refetchInterval: 30000,
  });
}
export const errorText = (error: unknown, fallback: string) =>
  error instanceof Error && error.message ? error.message : fallback;

export function Instructions() {
  const client = useQueryClient();
  const query = useInstructions();
  const [draft, setDraft] = useState<Configuration | null>(null);
  const [repo, setRepo] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const config = draft ?? query.data;
  const setSkills = (skills: Skill[]) => config && setDraft({ ...config, skills });
  async function save() {
    if (!config) return;
    setBusy(true);
    setStatus("");
    try {
      await request("POST", "/owner/instructions", sourceEdit(config));
      setDraft(null);
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved on the hub. Delivery to each machine is shown below.");
    } catch (e) {
      setStatus(errorText(e, "Could not save global instructions."));
    } finally {
      setBusy(false);
    }
  }
  function add() {
    if (!config) return;
    try {
      const url = new URL(repo);
      const name =
        url.pathname
          .split("/")
          .filter(Boolean)
          .at(-1)
          ?.replace(/\.git$/, "") ?? "";
      if (
        url.protocol !== "https:" ||
        url.hostname !== "github.com" ||
        url.username ||
        url.password ||
        url.port ||
        url.search ||
        url.hash ||
        url.pathname.split("/").filter(Boolean).length !== 2 ||
        !name
      )
        throw new Error("Enter a GitHub repository URL.");
      if (config.skills.some((s) => s.name === name)) throw new Error("This skill name is already in use.");
      setSkills([...config.skills, { name, repo, subpath: "", commit: "", enabled: true }]);
      setRepo("");
      setStatus("Added. Save to apply.");
    } catch (e) {
      setStatus(errorText(e, "Enter a GitHub repository URL."));
    }
  }
  return (
    <section className="bare" aria-label="Global instructions">
      <p className="muted">
        They come after VegetableOS’s built-in guidance. A workspace can add its own in its Instructions tab,
        and agents still read the AGENTS.md and CLAUDE.md files in your repositories.
      </p>
      {query.isPending && <p role="status">Loading global instructions…</p>}
      {query.isError && (
        <p role="alert">Could not load global instructions. Try again when the hub returns.</p>
      )}
      {query.data?.store_error && <p role="alert">{query.data.store_error}</p>}
      {config && (
        <fieldset disabled={busy} aria-label="Instructions and skills">
          <label>
            Global instructions
            <textarea
              value={config.agents}
              onChange={(e) => setDraft({ ...config, agents: e.target.value })}
            />
          </label>
          <h2>Skills</h2>
          <p className="help">
            Skills from GitHub, installed in every workspace unless a workspace turns them off.
          </p>
          <ul className="default-skills">
            {config.skills.map((skill, index) => (
              <li key={skill.name}>
                <label>
                  <input
                    type="checkbox"
                    checked={skill.enabled}
                    onChange={(e) =>
                      setSkills(
                        config.skills.map((s, i) => (i === index ? { ...s, enabled: e.target.checked } : s)),
                      )
                    }
                  />{" "}
                  {skill.name}
                </label>
                <p className="help">
                  {skill.repo} · {skill.commit ? `pinned ${skill.commit.slice(0, 7)}` : "latest on save"}
                </p>
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={`Update ${skill.name} to latest`}
                  disabled={!skill.commit}
                  onClick={() => {
                    setSkills(config.skills.map((s, i) => (i === index ? { ...s, commit: "" } : s)));
                    setStatus(`${skill.name} updates to its latest commit when you save.`);
                  }}
                >
                  Update to latest
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={`Remove ${skill.name}`}
                  onClick={() => {
                    setSkills(config.skills.filter((_, i) => i !== index));
                    setStatus(`${skill.name} is removed when you save.`);
                  }}
                >
                  Remove
                </Button>
              </li>
            ))}
          </ul>
          <div className="skill-add">
            <label>
              Repository URL
              <input
                type="url"
                value={repo}
                placeholder="https://github.com/owner/skill"
                onChange={(e) => setRepo(e.target.value)}
              />
            </label>
            <Button variant="outline" disabled={!repo.trim()} onClick={add}>
              Add skill
            </Button>
          </div>
          <div className="settings-actions save-row">
            <Button onClick={() => void save()}>{busy ? "Saving…" : "Save global instructions"}</Button>
          </div>
        </fieldset>
      )}
      {draft && (
        <Button
          variant="outline"
          disabled={busy}
          onClick={() => {
            setDraft(null);
            setStatus("Unsaved changes discarded.");
          }}
        >
          Discard unsaved changes
        </Button>
      )}
      <p role="status">{status}</p>
      {query.data && <DeliveryStatus config={query.data} />}
    </section>
  );
}
