import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import type { McpEntry } from "./workspace-mcp";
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
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["instructions"],
    queryFn: async () => {
      const value = (await request("GET", "/owner/instructions")) as Configuration;
      if (!value || typeof value.agents !== "string" || !Array.isArray(value.skills))
        throw new Error("Instructions unavailable");
      return value;
    },
  });
  const [draft, setDraft] = useState<Configuration | null>(null);
  const [repo, setRepo] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const config = draft ?? query.data;
  async function save() {
    if (!config) return;
    setBusy(true);
    setStatus("");
    try {
      await request("POST", "/owner/instructions", {
        agents: config.agents,
        skills: config.skills.map(
          ({ name, repo, subpath, commit, enabled, workspaces, excluded_workspaces }) => ({
            name,
            repo,
            subpath,
            commit,
            enabled,
            workspaces,
            excluded_workspaces,
          }),
        ),
        revision: config.revision,
      });
      setDraft(null);
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved. Offline machines sync when they reconnect.");
    } catch (e) {
      setStatus(String(e));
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
      setDraft({
        ...config,
        skills: [...config.skills, { name, repo, subpath: "", commit: "", enabled: true }],
      });
      setRepo("");
      setStatus("");
    } catch (e) {
      setStatus(String(e));
    }
  }
  return (
    <section aria-labelledby="instructions-title">
      <h1 id="instructions-title">Agent defaults</h1>
      <p>
        Default instructions and skills for your workspaces. Change a workspace’s choices in its Agent context
        tab.
      </p>
      {query.isPending && <p role="status">Loading agent defaults…</p>}
      {query.isError && <p role="alert">Could not load agent defaults. Try again when the hub returns.</p>}
      {query.data?.store_error && <p role="alert">{query.data.store_error}</p>}
      {config && (
        <fieldset disabled={busy}>
          <legend>Instructions and skills</legend>
          <label>
            Fleet AGENTS.md
            <textarea
              aria-label="Fleet AGENTS.md"
              value={config.agents}
              onChange={(e) => setDraft({ ...config, agents: e.target.value })}
            />
          </label>
          <h2>Skills</h2>
          <ul className="default-skills">
            {config.skills.map((skill, index) => (
              <li key={skill.name}>
                <label>
                  <input
                    type="checkbox"
                    checked={skill.enabled}
                    onChange={(e) =>
                      setDraft({
                        ...config,
                        skills: config.skills.map((s, i) =>
                          i === index ? { ...s, enabled: e.target.checked } : s,
                        ),
                      })
                    }
                  />{" "}
                  {skill.name}
                </label>
                <p className="help">{skill.repo}</p>
                <p className="help">
                  Commit: <code>{skill.commit || "Resolved to the current commit when saved"}</code>
                </p>
              </li>
            ))}
          </ul>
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
          <p className="help">
            New skills use the repository’s current commit. The saved commit is shown above.
          </p>
          <Button onClick={() => void save()}>{busy ? "Saving…" : "Save agent defaults"}</Button>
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
      <details>
        <summary>Machine sync</summary>
        <ul>
          {Object.entries(query.data?.machines ?? {}).map(([node, result]) => (
            <li key={node}>
              {node}:{" "}
              {result.error ??
                (result.revision === query.data?.revision ? (result.status ?? "Synced") : "Pending sync")}
            </li>
          ))}
        </ul>
      </details>
    </section>
  );
}
