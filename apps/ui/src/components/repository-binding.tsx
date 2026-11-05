import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { request } from "@/lib/api";
import { Button } from "./ui/button";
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
  const bound = Boolean(status?.repository && status.state !== "unbound");
  const reason = status?.reason
    ? ((
        {
          apply_incomplete: "Repository apply needs recovery on the hub; retained state is preserved.",
          workspace_missing: "The workspace is missing. Unbind this repository first.",
          workspace_identity_changed:
            "This name belongs to a different workspace. Unbind and archive the old state first.",
          receiver_inactive: "The repository receiver is disabled or inactive.",
          configuration_invalid: "Repository configuration is invalid; inspect it on the hub.",
        } as Record<string, string>
      )[status.reason] ?? "Repository unavailable; inspect it on the hub.")
    : "";
  return (
    <div className="repository-binding">
      <div className="settings-row">
        <div>
          <strong>{status?.repository ? <code>{status.repository}</code> : "Not connected"}</strong>
          <p>
            {status?.repository && status.state !== "unbound"
              ? `Bound · ${status.state}`
              : "Agents in this workspace cannot push or open pull requests yet."}
          </p>
          {reason && <p role="status">{reason}</p>}
        </div>
        <div className="settings-row-actions">
          <Button
            type="button"
            variant={bound ? "outline" : "default"}
            disabled={busy || status?.state === "needs recovery"}
            aria-expanded={repositories !== null && repositories.length > 0}
            onClick={() => void discover()}
          >
            {bound ? "Change repository" : "Connect repository"}
          </Button>
          {bound && (
            <Button type="button" variant="outline" disabled={busy} onClick={() => void prepare(false)}>
              Unbind repository
            </Button>
          )}
        </div>
      </div>
      {repositories && repositories.length > 0 && (
        <div className="confirm">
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
          <div className="confirm-actions">
            <Button type="button" disabled={busy || !selected} onClick={() => void prepare(true)}>
              Prepare repository approval
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={() => setRepositories(null)}>
              Cancel
            </Button>
          </div>
        </div>
      )}
      {message && (
        <p role="status" className="help">
          {message}
        </p>
      )}
    </div>
  );
}
