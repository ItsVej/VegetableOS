import type { McpEntry } from "./workspace-mcp";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";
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
export type Configuration = {
  agents: string;
  workspace_agents?: Record<string, string>;
  workspace_mcp?: Record<string, Record<string, McpEntry>>;
  mcp_catalog?: { name: string; version: string }[];
  skills: Skill[];
  machines: Record<string, { revision?: string; status?: string; error?: string }>;
  revision: string;
  store_error?: string | null;
};
const emptySkill = (): Skill => ({ name: "", repo: "", subpath: "", commit: "", enabled: true });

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
  const trimmedCommit = skill.commit.trim();
  if (!trimmedCommit) return "Enter an exact 40-character lowercase hexadecimal commit SHA.";
  if (/[A-F]/.test(skill.commit)) {
    return "Commit SHA must use lowercase letters (a–f).";
  }
  if (skill.commit.length !== 40) {
    return `Commit SHA must be exactly 40 characters (currently ${skill.commit.length}). Branch or tag names are not accepted.`;
  }
  if (!/^[a-f0-9]{40}$/.test(skill.commit)) {
    return "Commit SHA must contain only hexadecimal characters (0–9, a–f). Branch or tag names are not accepted.";
  }
  return null;
}

export function Instructions() {
  const id = useId();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["instructions"],
    queryFn: async () => {
      const value = (await request("GET", "/owner/instructions")) as Configuration;
      if (!value || typeof value.agents !== "string" || !Array.isArray(value.skills) || !value.machines)
        throw new Error("Invalid instructions response");
      return value;
    },
    refetchInterval: 60000,
  });
  const [draft, setDraftState] = useState<{
    agents: string;
    skills: Skill[];
    revision?: string | undefined;
  } | null>(null);
  function setDraft(value: { agents: string; skills: Skill[] } | null) {
    setDraftState((previous) =>
      value ? { ...value, revision: previous?.revision ?? query.data?.revision } : null,
    );
  }
  const [skill, setSkill] = useState(emptySkill);
  const [status, setStatus] = useState("");
  const [saving, setSaving] = useState(false);
  const config = draft ?? query.data;
  async function save() {
    if (!config) return;
    if (
      new TextEncoder().encode(config.agents).length > 65536 ||
      config.skills.some((s) => !/^[a-f0-9]{40}$/.test(s.commit))
    ) {
      setStatus("Use at most 65536 bytes and exact 40-character commit SHAs.");
      return;
    }
    setSaving(true);
    setStatus("");
    try {
      await request("POST", "/owner/instructions", {
        agents: config.agents,
        revision: config.revision,
        skills: config.skills.map(
          ({ name, repo, subpath, commit, enabled, workspaces, excluded_workspaces }) => ({
            name,
            repo,
            subpath,
            commit,
            enabled,
            ...(excluded_workspaces === undefined ? {} : { excluded_workspaces }),
            ...(workspaces === undefined ? {} : { workspaces }),
          }),
        ),
      });
      setDraft(null);
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved. Offline machines sync when they reconnect.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not save instructions.");
    } finally {
      setSaving(false);
    }
  }
  return (
    <section aria-labelledby={"instructions-title"}>
      <h2 id={"instructions-title"}>Agent instructions &amp; skills</h2>
      <p>
        Skills default to all workspaces; chosen targets apply only there. Built-in VegetableOS guidance stays
        included. Vej provides advisory shadow-scoring and guidance only; models never authorize changes to
        permissions. Your machines enforce permissions and verify your passkey for changes that grant more
        access. Your signed-in session can save these instructions without another passkey approval.
      </p>
      {query.isError && <p role="alert">Could not load skills and instructions.</p>}
      {query.data?.store_error && <p role="alert">{query.data.store_error}</p>}
      {config && (
        <fieldset disabled={saving}>
          <legend>Agent instructions and skills</legend>
          {
            <>
              <label>
                Agent instructions (Fleet AGENTS.md)
                <textarea
                  aria-label="Fleet AGENTS.md"
                  value={config.agents}
                  onChange={(e) => setDraft({ agents: e.target.value, skills: config.skills })}
                />
              </label>
              <details open>
                <summary>Agent instructions preview</summary>
                <pre className="whitespace-pre-wrap">{config.agents}</pre>
              </details>
            </>
          }
          <ul>
            {config.skills.map((row, index) => (
              <li key={row.name}>
                <strong>{row.name}</strong>{" "}
                <span>
                  {row.repo} / {row.subpath}
                </span>
                {Boolean(row.excluded_workspaces?.length) && (
                  <p>
                    Excluded workspaces: {row.excluded_workspaces?.join(", ")}{" "}
                    <Button
                      variant="outline"
                      onClick={() =>
                        setDraft({
                          agents: config.agents,
                          skills: config.skills.map((s, i) =>
                            i === index ? { ...s, excluded_workspaces: [] } : s,
                          ),
                        })
                      }
                    >
                      Clear exclusions for {row.name}
                    </Button>
                  </p>
                )}
                <label>
                  Target mode for {row.name}
                  <select
                    value={row.workspaces == null ? "all" : "selected"}
                    onChange={(e) =>
                      setDraft({
                        agents: config.agents,
                        skills: config.skills.map((s, i) =>
                          i === index
                            ? {
                                ...s,
                                workspaces: e.target.value === "all" ? null : [],
                              }
                            : s,
                        ),
                      })
                    }
                  >
                    <option value="all">All workspaces</option>
                    <option value="selected">Selected workspaces</option>
                  </select>
                </label>
                <label>
                  Workspaces for {row.name} (comma-separated node/workspace)
                  <input
                    disabled={row.workspaces == null}
                    value={row.workspaces?.join(", ") ?? ""}
                    onChange={(e) =>
                      setDraft({
                        agents: config.agents,
                        skills: config.skills.map((s, i) =>
                          i === index
                            ? {
                                ...s,
                                workspaces: e.target.value.trim()
                                  ? e.target.value.split(",").map((t) => t.trim())
                                  : [],
                              }
                            : s,
                        ),
                      })
                    }
                  />
                </label>
                <label>
                  Commit for {row.name}
                  <input
                    value={row.commit}
                    pattern="[a-f0-9]{40}"
                    aria-invalid={!/^[a-f0-9]{40}$/.test(row.commit)}
                    onChange={(e) =>
                      setDraft({
                        agents: config.agents,
                        skills: config.skills.map((s, i) =>
                          i === index ? { ...s, commit: e.target.value } : s,
                        ),
                      })
                    }
                  />
                </label>
                {!/^[a-f0-9]{40}$/.test(row.commit) && (
                  <p role="alert" className="text-xs text-danger">
                    Must be an exact 40-character lowercase hex SHA. Branches or tags are not accepted.
                  </p>
                )}
                <label>
                  <input
                    type="checkbox"
                    checked={row.enabled}
                    onChange={(e) =>
                      setDraft({
                        agents: config.agents,
                        skills: config.skills.map((s, i) =>
                          i === index ? { ...s, enabled: e.target.checked } : s,
                        ),
                      })
                    }
                  />
                  Enabled {row.name}
                </label>
                <Button
                  variant="outline"
                  onClick={() =>
                    setDraft({ agents: config.agents, skills: config.skills.filter((_, i) => i !== index) })
                  }
                >
                  Remove {row.name}
                </Button>
              </li>
            ))}
          </ul>
          <div>
            <label>
              Folder name
              <input value={skill.name} onChange={(e) => setSkill({ ...skill, name: e.target.value })} />
            </label>
            <label>
              Repository URL
              <input
                type="url"
                placeholder="https://github.com/owner/repository"
                value={skill.repo}
                onChange={(e) => setSkill({ ...skill, repo: e.target.value })}
              />
            </label>
            <label>
              Subdirectory (optional)
              <input
                value={skill.subpath}
                onChange={(e) => setSkill({ ...skill, subpath: e.target.value })}
              />
            </label>
            <label>
              Commit SHA
              <input
                value={skill.commit}
                aria-describedby={`${id}-commit-sha-constraint`}
                aria-invalid={Boolean(skill.commit && !/^[a-f0-9]{40}$/.test(skill.commit))}
                onChange={(e) => setSkill({ ...skill, commit: e.target.value })}
              />
            </label>
            <p id={`${id}-commit-sha-constraint`} className="text-xs text-muted-foreground my-1">
              Must be an exact 40-character lowercase hexadecimal Git commit hash (SHA-1). Branch names (e.g.
              main) and tags are unresolved and not accepted.
            </p>
            {(() => {
              const disabledReason = getAddSkillDisabledReason(
                skill,
                config.skills.map((s) => s.name),
              );
              return (
                <div className="my-2">
                  <Button
                    variant="outline"
                    disabled={Boolean(disabledReason)}
                    aria-describedby={disabledReason ? `${id}-add-skill-disabled-reason` : undefined}
                    onClick={() => {
                      setDraft({
                        agents: config.agents,
                        skills: [...config.skills, skill],
                      });
                      setSkill(emptySkill());
                    }}
                  >
                    Add skill
                  </Button>
                  {disabledReason && (
                    <p id={`${id}-add-skill-disabled-reason`} className="text-xs text-muted-foreground mt-1">
                      {disabledReason}
                    </p>
                  )}
                </div>
              );
            })()}
          </div>
          <Button onClick={save}>Save skills and instructions</Button>
        </fieldset>
      )}
      <Button
        variant="outline"
        onClick={async () => {
          setDraft(null);
          await query.refetch();
          setStatus("Reloaded saved instructions.");
        }}
      >
        Reload saved instructions
      </Button>
      <p role="status">{saving ? "Fetching pinned skills and syncing machines…" : status}</p>
      <h3>Machine sync</h3>
      <ul>
        {Object.entries(query.data?.machines ?? {}).map(([node, result]) => (
          <li key={node}>
            {node}:{" "}
            {result.error ??
              (result.revision === query.data?.revision ? (result.status ?? "Synced") : "Pending sync")}
          </li>
        ))}
      </ul>
    </section>
  );
}
