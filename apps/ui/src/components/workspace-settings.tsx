import { useQuery, useQueryClient } from "@tanstack/react-query";
import { request } from "@/lib/api";
import { GitHubConnect } from "./github-connect";
import type { Setup } from "./start-work";
import { useLocation } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { RepositoryBinding } from "./repository-binding";
import { T3Connect } from "./t3-connect";
import { WorkspaceDelete } from "./workspace-delete";
import { useIsHub, useWorkspace } from "./workspace-page";
import { Button } from "./ui/button";
import { WorkspaceUsage } from "./workspace-usage";

export function WorkspaceSettingsTab({ node, workspace: name }: { node: string; workspace: string }) {
  const { workspace } = useWorkspace(node, name);
  const client = useQueryClient();
  const isHub = useIsHub(node);
  const status = useQuery({
    queryKey: ["start-work", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<Setup>,
    enabled: isHub,
    retry: false,
  });
  const [refreshing, setRefreshing] = useState(false);
  const [refreshStatus, setRefreshStatus] = useState("");
  async function refreshPackages() {
    setRefreshing(true);
    setRefreshStatus("");
    try {
      await request("POST", "/owner/updates/packages", { node, workspace: name });
      setRefreshStatus("Workspace packages updated. The workspace is stopped; start it when you are ready.");
    } catch (error) {
      setRefreshStatus(String(error));
    } finally {
      await client.invalidateQueries({ queryKey: ["start-work", node] });
      setRefreshing(false);
    }
  }
  const ready = workspace !== undefined;
  const hash = useLocation({ select: (location) => location.hash });
  // "Delete workspace…" lands here, also from this tab; move focus so keyboard and screen-reader users know where they are.
  useEffect(() => {
    if (ready && hash === "danger-zone") document.getElementById("danger-title")?.focus();
    if (ready && hash === "repository-title") document.getElementById("repository-title")?.focus();
  }, [ready, hash]);
  if (!workspace) return null;
  return (
    <>
      <section className="panel" aria-labelledby="resources-title">
        <div className="panel-head">
          <h2 id="resources-title">Resources</h2>
          <p>Set when the workspace was created. Disk space is used only as you fill it.</p>
        </div>
        <dl className="facts facts-grid">
          {(
            [
              ["Disk", workspace.size],
              ["CPUs", workspace.cpus],
              ["Memory", workspace.memory],
              ["System version", workspace.template],
            ] as const
          ).map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd className="mono">{value ?? "Unavailable"}</dd>
            </div>
          ))}
          <div>
            <dt>Created</dt>
            <dd>
              {workspace.created_at ? (
                <time dateTime={workspace.created_at}>{new Date(workspace.created_at).toLocaleString()}</time>
              ) : (
                "Unavailable"
              )}
            </dd>
          </div>
        </dl>
      </section>
      <section className="panel" aria-labelledby="repository-title">
        <div className="panel-head">
          <h2 id="repository-title" tabIndex={-1}>
            Repository
          </h2>
          <p>Lets agents open pull requests on one GitHub repository. Binding needs your passkey.</p>
          <p>
            For cloning, add the <a href="/settings/agent-defaults#ssh-key">shared workspace SSH key</a> to
            your Git provider.
          </p>
        </div>
        {isHub ? (
          <>
            <RepositoryBinding node={node} workspace={workspace.name} status={workspace.repository_binding} />
            {status.data?.github && (
              <GitHubConnect node={node} workspace={workspace.name} status={status.data.github} />
            )}
          </>
        ) : (
          <p className="help">Repository binding is available only on the hub.</p>
        )}
      </section>
      <section className="panel" aria-labelledby="t3-connect-title">
        <div className="panel-head">
          <h2 id="t3-connect-title">T3 Connect</h2>
          <p>Connect this workspace to T3 Code and mobile with your T3 account.</p>
        </div>
        <T3Connect node={node} workspace={workspace.name} enabled={Boolean(workspace.t3_connect)} />
      </section>
      <section className="panel" aria-labelledby="packages-title">
        <div className="panel-head">
          <h2 id="packages-title">Update workspace packages</h2>
          <p>
            A checkpoint comes first. Then the workspace stops and its system disk is replaced from a verified
            signed release. Only /workspace is kept; files and sign-ins elsewhere on the system disk are
            replaced. Stop active tasks first.
          </p>
        </div>
        <Button variant="outline" disabled={refreshing} onClick={() => void refreshPackages()}>
          {refreshing ? "Updating workspace packages…" : "Update workspace packages"}
        </Button>
        <p role="status">{refreshStatus}</p>
      </section>
      <section className="panel" aria-labelledby="usage-title">
        <div className="panel-head">
          <h2 id="usage-title">Usage</h2>
          <p>Read only. Daily records can be delayed or incomplete.</p>
        </div>
        <WorkspaceUsage node={node} workspace={workspace.name} />
      </section>
      <section className="panel danger-zone" id="danger-zone" aria-labelledby="danger-title">
        <div className="panel-head">
          <h2 id="danger-title" tabIndex={-1}>
            Danger zone
          </h2>
          <p>Deleting removes the VM, its disk and every snapshot. Pushed code and sent messages stay.</p>
        </div>
        {workspace.delete_blocked_reason === null ? (
          <WorkspaceDelete node={node} name={workspace.name} />
        ) : (
          <p className="help">
            {workspace.delete_blocked_reason ?? "Deletion unavailable: update this machine."}
          </p>
        )}
      </section>
    </>
  );
}
