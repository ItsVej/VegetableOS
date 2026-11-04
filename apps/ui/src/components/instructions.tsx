import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { Button } from "./ui/button";
type Skill = { name: string; repo: string; subpath: string; commit: string; enabled: boolean };
type Configuration = {
  agents: string;
  skills: Skill[];
  machines: Record<string, { revision?: string; status?: string; error?: string }>;
  revision: string;
  store_error?: string | null;
};
const emptySkill = (): Skill => ({ name: "", repo: "", subpath: "", commit: "", enabled: true });
export function Instructions() {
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
  const [draft, setDraft] = useState<{ agents: string; skills: Skill[] } | null>(null);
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
        skills: config.skills.map(({ name, repo, subpath, commit, enabled }) => ({
          name,
          repo,
          subpath,
          commit,
          enabled,
        })),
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
    <section aria-labelledby="instructions-title">
      <h2 id="instructions-title">Skills &amp; instructions</h2>
      <p>
        Applies to every workspace. Built-in VegetableOS guidance stays included. Your signed-in session can
        save these changes without another passkey approval.
      </p>
      {query.isError && <p role="alert">Could not load skills and instructions.</p>}
      {query.data?.store_error && <p role="alert">{query.data.store_error}</p>}
      {config && (
        <fieldset disabled={saving}>
          <legend>Fleet skills and instructions</legend>
          <label>
            Fleet AGENTS.md
            <textarea
              value={config.agents}
              onChange={(e) => setDraft({ agents: e.target.value, skills: config.skills })}
            />
          </label>
          <details open>
            <summary>Fleet instructions preview</summary>
            <pre className="whitespace-pre-wrap">{config.agents}</pre>
          </details>
          <ul>
            {config.skills.map((row, index) => (
              <li key={row.name}>
                <strong>{row.name}</strong>{" "}
                <span>
                  {row.repo} / {row.subpath}
                </span>
                <label>
                  Commit for {row.name}
                  <input
                    value={row.commit}
                    pattern="[a-f0-9]{40}"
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
              <input value={skill.commit} onChange={(e) => setSkill({ ...skill, commit: e.target.value })} />
            </label>
            <Button
              variant="outline"
              disabled={
                !/^[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}$/.test(skill.name) ||
                !skill.repo ||
                !/^[a-f0-9]{40}$/.test(skill.commit) ||
                config.skills.some((s) => s.name === skill.name)
              }
              onClick={() => {
                setDraft({ agents: config.agents, skills: [...config.skills, skill] });
                setSkill(emptySkill());
              }}
            >
              Add skill
            </Button>
          </div>
          <Button onClick={save}>Save skills and instructions</Button>
        </fieldset>
      )}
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
