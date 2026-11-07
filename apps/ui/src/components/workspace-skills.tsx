import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";
import { type Configuration, getAddSkillDisabledReason, type Skill } from "./instructions";
import { Button } from "./ui/button";

export function applies(skill: Skill, workspace: string) {
  return (
    !skill.excluded_workspaces?.includes(workspace) &&
    (skill.workspaces == null || skill.workspaces.includes(workspace))
  );
}
export function targetSkill(skill: Skill, workspace: string, enabled: boolean): Skill {
  return {
    ...skill,
    workspaces:
      skill.workspaces == null
        ? skill.workspaces
        : enabled
          ? [...new Set([...skill.workspaces, workspace])]
          : skill.workspaces.filter((t) => t !== workspace),
    excluded_workspaces: enabled
      ? skill.excluded_workspaces?.filter((t) => t !== workspace)
      : [...new Set([...(skill.excluded_workspaces ?? []), workspace])],
  };
}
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
export function WorkspaceSkills({ workspace }: { workspace: string }) {
  const id = useId();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["instructions"],
    queryFn: () => request("GET", "/owner/instructions") as Promise<Configuration>,
    refetchInterval: 60000,
  });
  const [node = "", name = ""] = workspace.split("/");
  const installed = useQuery({
    queryKey: ["installed-skills", workspace],
    queryFn: () =>
      request(
        "GET",
        `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/skills`,
      ) as Promise<{ state: string; skills: { name: string; description: string; location: string }[] }>,
    refetchInterval: 60000,
    retry: false,
  });
  const [draft, setDraft] = useState<Configuration | null>(null);
  const [skill, setSkill] = useState<Skill>({ name: "", repo: "", subpath: "", commit: "", enabled: true });
  const [status, setStatus] = useState("");
  const [saving, setSaving] = useState(false);
  const config = draft ?? query.data;
  function toggle(name: string, enabled: boolean) {
    if (config)
      setDraft({
        ...config,
        skills: config.skills.map((s) => (s.name === name ? targetSkill(s, workspace, enabled) : s)),
      });
  }
  async function save() {
    if (!config) return;
    setSaving(true);
    try {
      await request("POST", "/owner/instructions", sourceEdit(config));
      setDraft(null);
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved. Stopped workspaces apply on start; offline machines sync on reconnect.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not save skills.");
    } finally {
      setSaving(false);
    }
  }
  const disabledReason = getAddSkillDisabledReason(skill, config?.skills.map((s) => s.name) ?? []);
  return (
    <section aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`}>Skills</h3>
      <p>Changes here apply only to this workspace. Re-pin or remove a skill fleet-wide in Settings.</p>
      <h4>
        Installed in this workspace
        {installed.data?.state === "running" && ` (${installed.data.skills.length})`}
      </h4>
      <p>Includes skills installed directly by you or an agent.</p>
      {installed.isPending && <p>Checking installed skills…</p>}
      {installed.isError && (
        <p role="alert">
          Could not read installed skills.{" "}
          <button type="button" onClick={() => void installed.refetch()}>
            Retry
          </button>
        </p>
      )}
      {installed.data?.state === "stopped" && <p>Start this workspace to see its installed skills.</p>}
      {installed.data?.state === "running" &&
        (installed.data.skills.length ? (
          <ul>
            {installed.data.skills.map((s) => (
              <li key={s.location}>
                <strong>{s.name}</strong>
                {s.description && <p>{s.description}</p>}
                <code>{s.location}</code>
              </li>
            ))}
          </ul>
        ) : (
          <p>No installed skills found.</p>
        ))}
      <h4>Managed skills</h4>
      {query.isError && <p role="alert">Could not load skills.</p>}
      {config && (
        <fieldset disabled={saving}>
          <legend>Workspace skills</legend>
          <ul>
            {config.skills
              .filter((s) => applies(s, workspace))
              .map((s) => (
                <li key={s.name}>
                  <label>
                    <input type="checkbox" checked onChange={() => toggle(s.name, false)} />
                    {s.name}
                    {!s.enabled && " (disabled fleet-wide)"}
                  </label>
                  <span> {s.commit}</span>
                </li>
              ))}
          </ul>
          <label>
            Add existing skill here
            <select value="" onChange={(e) => toggle(e.target.value, true)}>
              <option value="">Choose a skill</option>
              {config.skills
                .filter((s) => !applies(s, workspace))
                .map((s) => (
                  <option key={s.name} value={s.name}>
                    {s.name}
                  </option>
                ))}
            </select>
          </label>
          <details>
            <summary>Add a new skill here</summary>
            <label>
              Folder name
              <input value={skill.name} onChange={(e) => setSkill({ ...skill, name: e.target.value })} />
            </label>
            <label>
              Repository URL
              <input
                type="url"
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
              <input value={skill.commit} onChange={(e) => setSkill({ ...skill, commit: e.target.value })} />
            </label>
            <Button
              disabled={Boolean(disabledReason)}
              onClick={() => {
                setDraft({ ...config, skills: [...config.skills, { ...skill, workspaces: [workspace] }] });
                setSkill({ name: "", repo: "", subpath: "", commit: "", enabled: true });
              }}
            >
              Add skill here
            </Button>
            {disabledReason && <p>{disabledReason}</p>}
          </details>
          <Button onClick={save}>Save workspace skills</Button>
          <Button
            variant="outline"
            onClick={async () => {
              setDraft(null);
              await query.refetch();
              setStatus("Reloaded saved skills.");
            }}
          >
            Reload saved skills
          </Button>
        </fieldset>
      )}
      <p role="status">{saving ? "Saving skills…" : status}</p>
    </section>
  );
}
