import { when } from "@/lib/age";
import { useQueryClient } from "@tanstack/react-query";
import { useLocation } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { request } from "@/lib/api";
import { spaced } from "@/lib/utils";
import { errorText } from "./instructions";
import { Button } from "./ui/button";
import { WorkspaceDelete } from "./workspace-delete";
import { useWorkspace } from "./workspace-page";
import { WorkspaceRecovery } from "./workspace-recovery";
import { WorkspaceUsage } from "./workspace-usage";

export function WindowsWorkspaceSettings({ node, name }: { node: string; name: string }) {
  const { windows } = useWorkspace(node, name);
  const hash = useLocation({ select: (location) => location.hash });
  const ready = windows !== undefined;
  useEffect(() => {
    if (ready && hash === "danger-zone") document.getElementById("danger-title")?.focus();
  }, [ready, hash]);
  if (!windows) return null;
  return (
    <section className="panel danger-zone" id="danger-zone" aria-labelledby="danger-title">
      <div className="panel-head">
        <h2 id="danger-title" tabIndex={-1}>
          Danger zone
        </h2>
      </div>
      {windows.delete_supported ? (
        <WorkspaceDelete node={node} name={name} windows />
      ) : (
        <p className="help">Update this machine to delete Windows workspaces from Canopy.</p>
      )}
    </section>
  );
}

export function WorkspaceSettingsTab({ node, workspace: name }: { node: string; workspace: string }) {
  const { workspace, listing } = useWorkspace(node, name);
  const client = useQueryClient();
  const [confirming, setConfirming] = useState(false);
  const [replacing, setReplacing] = useState(false);
  const [replaceStatus, setReplaceStatus] = useState("");
  async function replaceSystem() {
    setReplacing(true);
    setReplaceStatus("");
    try {
      await request("POST", "/owner/updates/packages", { node, workspace: name });
      setReplaceStatus("System disk replaced. The workspace is stopped; start it when you are ready.");
    } catch (error) {
      setReplaceStatus(`System disk not replaced: ${errorText(error, "the machine refused.")}`);
    } finally {
      await client.invalidateQueries({ queryKey: ["start-work", node] });
      setReplacing(false);
      setConfirming(false);
    }
  }
  const ready = workspace !== undefined;
  const hash = useLocation({ select: (location) => location.hash });
  // "Delete workspace…" lands here, also from this tab; move focus so keyboard and screen-reader users know where they are.
  useEffect(() => {
    if (ready && hash === "danger-zone") document.getElementById("danger-title")?.focus();
    if (ready && hash === "recovery") document.getElementById("recovery-title")?.focus();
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
              ["Disk", workspace.size && spaced(workspace.size)],
              ["CPUs", workspace.cpus],
              ["Memory", workspace.memory && spaced(workspace.memory)],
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
                <time dateTime={workspace.created_at}>{when(Date.parse(workspace.created_at))}</time>
              ) : (
                "Unavailable"
              )}
            </dd>
          </div>
        </dl>
      </section>
      <section className="panel" aria-labelledby="git-title">
        <div className="panel-head">
          <h2 id="git-title">Git and GitHub</h2>
          <p>
            Agents use normal <code>git</code> and <code>gh</code> commands. Add the{" "}
            <a href="/settings/agent-defaults#ssh-key">shared workspace SSH key</a> to your Git provider, or
            sign in with <code>gh auth login</code> inside the workspace.
          </p>
        </div>
      </section>
      <section className="panel" id="recovery" aria-labelledby="recovery-title">
        <div className="panel-head">
          <h2 id="recovery-title" tabIndex={-1}>
            Checkpoints
          </h2>
          <p>Save a checkpoint before risky work, and restore one if something goes wrong.</p>
        </div>
        {listing.data?.frozen && (
          <p role="alert">
            This machine is frosted.{" "}
            <a href={`/machines#machine-${encodeURIComponent(node)}`}>Thaw this machine</a> before starting
            work again.
          </p>
        )}
        <WorkspaceRecovery node={node} workspace={workspace.name} />
      </section>
      <section className="panel" aria-labelledby="system-title">
        <div className="panel-head">
          <h2 id="system-title">Replace system disk</h2>
          <p>
            Maintenance and recovery, not routine updates. Update agent CLIs inside the workspace with their
            own update commands.
          </p>
          <p>
            A checkpoint comes first. Then the workspace stops and its system disk is replaced from the
            verified signed release. Only /workspace is kept; files and sign-ins elsewhere on the system disk
            are replaced.
          </p>
        </div>
        {confirming ? (
          <div className="confirm-actions">
            <Button disabled={replacing} onClick={() => void replaceSystem()}>
              {replacing ? "Replacing system disk…" : "Stop workspace and replace system disk"}
            </Button>
            <Button variant="outline" disabled={replacing} onClick={() => setConfirming(false)}>
              Cancel
            </Button>
          </div>
        ) : (
          <Button variant="outline" onClick={() => setConfirming(true)}>
            Replace system disk…
          </Button>
        )}
        <p role="status">{replaceStatus}</p>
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
          <p>
            Deleting removes this workspace, its disk and every checkpoint. Pushed code and sent messages
            stay.
          </p>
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
