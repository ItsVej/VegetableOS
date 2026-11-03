import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { request } from "@/lib/api";
export function RepositoryBinding({
  node,
  workspace,
  status,
}: {
  node: string;
  workspace: string;
  status?: { state: string; repository?: string; reason?: string } | undefined;
}) {
  const client = useQueryClient();
  const [repositories, setRepositories] = useState<string[] | null>(null);
  const [selected, setSelected] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const path = `/owner/nodes/${encodeURIComponent(node)}/github-connect`;
  async function discover() {
    setBusy(true);
    try {
      const result = (await request("POST", path, { action: "status" })) as {
        refresh_error?: string;
        installations?: { repositories: { name: string }[] }[];
      };
      if (result.refresh_error) throw new Error("refresh failed");
      const rows = result.installations?.flatMap((i) => i.repositories.map((r) => r.name)) ?? [];
      setRepositories(rows);
      setSelected(rows[0] ?? "");
      setMessage(
        rows.length
          ? "Choose a repository, then prepare approval."
          : "Install the GitHub App on selected repositories on the hub, then refresh.",
      );
    } catch {
      setMessage("Repository discovery unavailable. Connect GitHub on the hub and retry.");
    } finally {
      setBusy(false);
    }
  }
  async function prepare(enabled: boolean) {
    setBusy(true);
    try {
      await request("POST", path, {
        action: enabled ? "bind" : "unbind",
        workspace,
        repository: enabled ? selected : status?.repository,
      });
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setMessage(
        "Review the repository operation in Approvals and approve it with your passkey. No change has been applied yet.",
      );
    } catch {
      setMessage("Repository approval could not be prepared. Refresh discovery and retry on the hub.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <div>
      <p>
        Repository: {status?.repository ?? "None"} · {status?.state ?? "not connected"}
      </p>
      {status?.reason && (
        <p role="status">
          {(
            {
              apply_incomplete: "Repository apply needs recovery on the hub; retained state is preserved.",
              workspace_missing: "The workspace is missing. Unbind this repository first.",
              workspace_identity_changed:
                "This name belongs to a different workspace. Unbind and archive the old state first.",
              receiver_inactive: "The repository receiver is disabled or inactive.",
              configuration_invalid: "Repository configuration is invalid; inspect it on the hub.",
            } as Record<string, string>
          )[status.reason] ?? "Repository unavailable; inspect it on the hub."}
        </p>
      )}
      <button
        type="button"
        disabled={busy || status?.state === "needs recovery"}
        onClick={() => void discover()}
      >
        Connect repository
      </button>
      {repositories && (
        <>
          <label>
            Repository for {workspace}
            <select value={selected} onChange={(e) => setSelected(e.target.value)}>
              {repositories.map((r) => (
                <option key={r} value={r}>
                  {r}
                </option>
              ))}
            </select>
          </label>
          <button type="button" disabled={busy || !selected} onClick={() => void prepare(true)}>
            Prepare repository approval
          </button>
        </>
      )}
      {status?.repository && status.state !== "unbound" && (
        <button type="button" disabled={busy} onClick={() => void prepare(false)}>
          Unbind repository
        </button>
      )}
      {message && <p role="status">{message}</p>}
    </div>
  );
}
