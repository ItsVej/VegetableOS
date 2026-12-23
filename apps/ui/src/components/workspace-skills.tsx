import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";
import {
  type Configuration,
  errorText,
  getAddSkillDisabledReason,
  GLOBAL_INSTRUCTIONS_HREF,
  type Skill,
  sourceEdit,
  useInstructions,
} from "./instructions";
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
export function WorkspaceSkills({ workspace, kind }: { workspace: string; kind?: "windows" | undefined }) {
  const id = useId();
  const client = useQueryClient();
  const query = useInstructions();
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
    enabled: kind !== "windows",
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
      setStatus("Saved on the hub. Delivery is shown in this workspace’s Instructions section.");
    } catch (error) {
      setStatus(errorText(error, "Could not save skills."));
    } finally {
      setSaving(false);
    }
  }
  const disabledReason = getAddSkillDisabledReason(skill, config?.skills.map((s) => s.name) ?? []);
  const managed = config?.skills.filter((s) => applies(s, workspace)) ?? [];
  return (
    <section aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>Skills</h2>
      <p>
        Changes here apply only to this workspace. Update or remove a skill everywhere in{" "}
        <a href={GLOBAL_INSTRUCTIONS_HREF}>Global instructions</a>.
      </p>
      {kind === "windows" ? (
        <p>
          Managed skills update while you are signed into Windows. Existing workspaces can enable updates from
          the VEGINSTR drive.
        </p>
      ) : (
        <>
          <h3>
            Installed in this workspace
            {installed.data?.state === "running" && ` (${installed.data.skills.length})`}
          </h3>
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
        </>
      )}
      <h3>Managed skills</h3>
      {query.isError && <p role="alert">Could not load skills.</p>}
      {config && (
        <fieldset disabled={saving} aria-label="Managed skills">
          {managed.length ? (
            <ul>
              {managed.map((s) => (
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
          ) : (
            <p>None in this workspace yet.</p>
          )}
          {/* Nothing to choose from is not offered as a choice. */}
          {config.skills.length > managed.length && (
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
          )}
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
              Commit SHA (optional; empty means latest)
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
