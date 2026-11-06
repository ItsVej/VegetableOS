import { useCallback, useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { request } from "@/lib/api";

type Status = {
  connection?: string;
  reason: string;
  install_url?: string;
  cache_age_seconds?: number | null;
  refresh_error?: string;
  installations?: { id: number; note?: string; repositories: { name: string; default_branch: string }[] }[];
};
export function GitHubConnect({
  node,
  status,
  workspace,
}: {
  node: string;
  status: Status;
  workspace?: string;
}) {
  const client = useQueryClient();
  const [organization, setOrganization] = useState("");
  const [form, setForm] = useState<{ action: string; manifest: unknown }>();
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const called = useRef(false);
  const path = `/owner/nodes/${encodeURIComponent(node)}/github-connect`;
  const act = useCallback(
    async (body: unknown) => {
      setBusy(true);
      setMessage("");
      try {
        const result = await request("POST", path, body);
        await client.invalidateQueries({ queryKey: ["start-work"] });
        await client.invalidateQueries({ queryKey: ["approvals"] });
        return result;
      } catch {
        setMessage(
          "GitHub connection could not be confirmed. Refresh its status before trying again. An expired callback needs a new App flow.",
        );
      } finally {
        setBusy(false);
      }
    },
    [client, path],
  );
  useEffect(() => {
    const params = new URLSearchParams(location.search);
    if ((!params.has("github_callback") && !params.has("github_installed")) || called.current) return;
    if (params.has("github_installed")) {
      called.current = true;
      history.replaceState(null, "", location.pathname + (workspace ? "#repository-title" : location.hash));
      if (workspace) {
        const row = document.getElementById("repository-title");
        row?.focus();
        row?.scrollIntoView?.();
      }
      void act({ action: "status" });
      return;
    }
    called.current = true;
    const state = params.get("state");
    const code = params.get("code");
    history.replaceState(null, "", location.pathname + (workspace ? "#repository-title" : location.hash));
    if (workspace) {
      const row = document.getElementById("repository-title");
      row?.focus();
      row?.scrollIntoView?.();
    }
    if (state && code)
      void act({ action: "convert", state, code }).then((result) => {
        if (result) setMessage("App created. Approve the host credential in Approvals with your passkey.");
      });
    else setMessage("GitHub callback is incomplete. Start a new App flow.");
  }, [act, workspace]);
  return (
    <div>
      <p>{status.reason}</p>
      <p>
        Inventory age:{" "}
        {status.cache_age_seconds == null ? "never refreshed" : `${status.cache_age_seconds} seconds`}.
      </p>
      {status.refresh_error && <p role="status">{status.refresh_error}</p>}
      <p>
        The App deliberately lacks workflows permission. GitHub rejects pushes touching .github/workflows.
      </p>
      {status.installations
        ?.filter((installation) => installation.note)
        .map((installation) => (
          <p key={installation.id}>
            Installation {installation.id}: {installation.note}
          </p>
        ))}
      {message && <p role="status">{message}</p>}
      {status.connection === "broken" ? (
        <button type="button" disabled={busy} onClick={() => void act({ action: "status" })}>
          Refresh after owner recovery on the hub
        </button>
      ) : status.connection === "legacy" ? (
        <p>Follow the host publisher migration runbook before connecting through Canopy.</p>
      ) : status.connection === "needs approval" ? (
        <>
          <a href="/approvals">Approve GitHub credential</a>
          <button type="button" disabled={busy} onClick={() => void act({ action: "prepare" })}>
            Prepare approval again
          </button>
        </>
      ) : status.install_url ? (
        <>
          <a href={status.install_url}>Install GitHub App on selected repositories</a>
          <button type="button" disabled={busy} onClick={() => void act({ action: "status" })}>
            Refresh GitHub status
          </button>
          {status.installations?.flatMap((installation) =>
            installation.repositories.map((repo) => (
              <p key={`${installation.id}-${repo.name}`}>
                {repo.name} — {repo.default_branch}
              </p>
            )),
          )}
          <p>
            Connect a repository from a workspace on the hub. Review its binding in Approvals and use your
            passkey. Repository rulesets and publication guards still apply.
          </p>
        </>
      ) : (
        <>
          <label>
            Organization (optional)
            <input
              value={organization}
              onChange={(e) => {
                setOrganization(e.target.value);
                setForm(undefined);
              }}
              pattern="[A-Za-z0-9-]{0,39}"
            />
          </label>
          <button
            type="button"
            disabled={busy}
            onClick={() =>
              void act({ action: "start", organization, workspace }).then((result) => {
                if (result) setForm(result as { action: string; manifest: unknown });
              })
            }
          >
            Create GitHub App
          </button>
          {form && (
            <form
              action={form.action}
              method="post"
              onSubmit={() => {
                try {
                  sessionStorage.setItem("veg-github-return", location.pathname);
                } catch {}
              }}
            >
              <input type="hidden" name="manifest" value={JSON.stringify(form.manifest)} />
              <button type="submit">Continue on GitHub</button>
            </form>
          )}
        </>
      )}
    </div>
  );
}
