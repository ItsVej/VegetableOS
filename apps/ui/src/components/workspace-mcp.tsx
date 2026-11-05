import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";
import type { Configuration } from "./instructions";
import { sourceEdit } from "./workspace-skills";
import { Button } from "./ui/button";

export type McpEntry =
  | { type: "catalog"; package: string }
  | { type: "remote"; url: string; sse?: boolean; env_names?: string[] }
  | { type: "stdio"; command: string; args?: string[]; env_names?: string[] };
function secretLiteral(value: string) {
  return (
    /^(sk-|gh[ops]_|github_pat_|glpat-|xox[abprs]-|AKIA|AIza|ya29\.|eyJ)/i.test(value) ||
    (value.length >= 24 && /^[a-z0-9_-]+$/i.test(value) && /[a-z]/i.test(value) && /[0-9]/.test(value))
  );
}
// Keep literals out of the owner transport, not just the persistent store.
export function customEntry(text: string): McpEntry {
  const entry = (() => {
    try {
      return JSON.parse(text);
    } catch {
      throw new Error("Invalid MCP JSON; use credential-free fields and set secret values only in T3 Code.");
    }
  })();
  const fail = () => {
    throw new Error(
      "Use credential-free MCP fields and environment variable names only. Set secret values in T3 Code for this workspace.",
    );
  };
  if (!entry || typeof entry !== "object" || Array.isArray(entry)) return fail();
  const allowed =
    entry.type === "remote"
      ? ["type", "url", "sse", "env_names"]
      : entry.type === "stdio"
        ? ["type", "command", "args", "env_names"]
        : entry.type === "catalog"
          ? ["type", "package"]
          : [];
  if (!allowed.length || Object.keys(entry).some((k) => !allowed.includes(k))) return fail();
  if (
    entry.env_names !== undefined &&
    (!Array.isArray(entry.env_names) ||
      entry.env_names.length > 32 ||
      entry.env_names.some((n: unknown) => typeof n !== "string" || !/^[A-Z_][A-Z0-9_]{0,63}$/.test(n)))
  )
    return fail();
  if (entry.type === "remote") {
    if (
      typeof entry.url !== "string" ||
      entry.url.length > 512 ||
      ((entry.env_names?.length ?? 0) > 0 && !entry.url.startsWith("https://")) ||
      (entry.env_names?.length ?? 0) > 1 ||
      !/^https?:\/\/[a-zA-Z0-9.:-]+(?:\/[^@?#%\s]*)?$/.test(entry.url) ||
      entry.url.split("/").some((p: string) => p.length > 64 || secretLiteral(p)) ||
      (entry.sse !== undefined && typeof entry.sse !== "boolean")
    )
      return fail();
  } else if (entry.type === "stdio") {
    if (
      typeof entry.command !== "string" ||
      entry.command.length > 240 ||
      !/^\/[a-zA-Z0-9/._-]+$/.test(entry.command) ||
      entry.command.includes("..")
    )
      return fail();
    if (
      entry.args !== undefined &&
      (!Array.isArray(entry.args) ||
        entry.args.length > 32 ||
        entry.args.some(
          (a: unknown) =>
            typeof a !== "string" ||
            a.length > 240 ||
            a === "-k" ||
            a.split(/[\s/:]/).some(secretLiteral) ||
            /\p{Cc}/u.test(a) ||
            /[=@?#%]|token|secret|password|key|auth|bearer|credential|header|: |:\/\//i.test(a) ||
            a.split("/").some((p) => p.length > 64 || secretLiteral(p)),
        ))
    )
      return fail();
  } else if (!["clock", "workspace-info"].includes(entry.package)) return fail();
  return entry;
}
export function WorkspaceMcp({ workspace }: { workspace: string }) {
  const id = useId();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ["instructions"],
    queryFn: () => request("GET", "/owner/instructions") as Promise<Configuration>,
  });
  const [name, setName] = useState("");
  const [entry, setEntry] = useState('{"type":"remote","url":"https://example.com/mcp","env_names":[]}');
  const [catalog, setCatalog] = useState("clock");
  const [status, setStatus] = useState("");
  const [saving, setSaving] = useState(false);
  async function save(remove?: string, fromCatalog = false) {
    const config = query.data;
    if (!config) return;
    setSaving(true);
    try {
      const servers = { ...config.workspace_mcp?.[workspace] };
      if (remove) delete servers[remove];
      else {
        if (!/^[a-z0-9-]{1,64}$/.test(name) || name === "veg-mcp")
          throw new Error(
            "Enter a server name using lowercase letters, numbers and dashes; veg-mcp is reserved.",
          );
        servers[name] = fromCatalog ? { type: "catalog", package: catalog } : customEntry(entry);
      }
      await request(
        "POST",
        "/owner/instructions",
        sourceEdit({ ...config, workspace_mcp: { ...config.workspace_mcp, [workspace]: servers } }),
      );
      await client.invalidateQueries({ queryKey: ["instructions"] });
      setStatus("Saved. Running workspaces sync now; stopped workspaces apply on start.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not save MCP servers.");
    } finally {
      setSaving(false);
    }
  }
  return (
    <section aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`}>MCP servers</h3>
      <p>
        For public remote endpoints, enable “Allow internet” in this workspace’s Network section. Saving MCP
        servers does not open network access.
      </p>
      <p>
        Remote entries accept at most one environment name for bearer authentication and require HTTPS. Legacy
        SSE applies to compatible harnesses; OpenCode negotiates automatically and Codex needs HTTP. Enter
        secret values only in T3 Code for this workspace. VegetableOS accepts environment variable names only,
        never header or environment values.
      </p>
      {query.isError && <p role="alert">Could not load MCP servers.</p>}
      <p>veg-mcp — built-in, always present</p>
      {query.data && (
        <fieldset disabled={saving}>
          <legend>Workspace MCP servers</legend>
          <ul>
            {Object.entries(query.data.workspace_mcp?.[workspace] ?? {}).map(([key, value]) => (
              <li key={key}>
                {key} ({value.type}){" "}
                {value.type === "remote" && "— needs “Allow internet” in Network for public endpoints"}
                {value.type !== "catalog" && !!value.env_names?.length && (
                  <p>Set these in T3 Code for this workspace: {value.env_names.join(", ")}</p>
                )}
                <Button variant="outline" onClick={() => void save(key)}>
                  Remove {key}
                </Button>
              </li>
            ))}
          </ul>
          <label>
            Server name
            <input value={name} onChange={(e) => setName(e.target.value)} />
          </label>
          <label>
            Catalog
            <select value={catalog} onChange={(e) => setCatalog(e.target.value)}>
              {query.data.mcp_catalog?.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} {p.version}
                </option>
              ))}
            </select>
          </label>
          <Button onClick={() => void save(undefined, true)}>Add from catalog</Button>
          <label>
            Custom entry (JSON)
            <textarea value={entry} onChange={(e) => setEntry(e.target.value)} />
          </label>
          <p>
            Use type remote with url and env_names, and optional sse: true, or type stdio with an absolute
            command, args and env_names. Custom commands must already be installed.
          </p>
          <Button onClick={() => void save()}>Save custom server</Button>
        </fieldset>
      )}
      <p role="status">{saving ? "Saving MCP servers…" : status}</p>
    </section>
  );
}
