import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { request } from "@/lib/api";
import { Button } from "./ui/button";
import { type Machine, VegIcon } from "./vegetables";

type Rollout = { state: string; error?: string; undo_failures?: string[] };
export type UpdateRow = {
  rollout?: Rollout;
  node: string;
  name: string;
  error?: string;
  result?: {
    current_version: string;
    current_digest: string;
    available: boolean;
    checked_at: number;
    target: { version: string; image_digest: string };
    progress: { state: string; error?: string };
    rollout?: Rollout;
  };
};
export const updatePlan = () => request("GET", "/owner/updates") as Promise<UpdateRow[]>;
const selectableUpdate = (row: UpdateRow) =>
  row.result?.available && row.result.progress.state !== "undo_failed";
export function UpdateNotice() {
  const plan = useQuery({ queryKey: ["updates"], queryFn: updatePlan, retry: false, staleTime: 300000 });
  return plan.data?.some(selectableUpdate) ? (
    <li>
      <a className="setup-update-notice" href="/settings/machines#updates">
        <strong>Update available</strong>
        <span>Review the latest VegetableOS release in Settings.</span>
      </a>
    </li>
  ) : null;
}
export function Updates() {
  const client = useQueryClient();
  const plan = useQuery({
    queryKey: ["updates"],
    queryFn: updatePlan,
    retry: false,
    refetchInterval: 300000,
  });
  const machines = useQuery({
    queryKey: ["machine-names"],
    queryFn: () => request("GET", "/owner/nodes") as Promise<Machine[]>,
    retry: false,
  });
  const hardware = useQuery({
    queryKey: ["adoption"],
    queryFn: () => request("GET", "/owner/adoption") as Promise<{ fingerprint: string; model: string }[]>,
    retry: false,
  });
  const [selection, setSelected] = useState<string[] | null>(null);
  const available = plan.data?.filter(selectableUpdate).map((row) => row.node) ?? [];
  const selected = (selection ?? available).filter((id) => available.includes(id));
  const release = plan.data?.find((row) => row.result?.available)?.result?.target.version;
  // The hub reports one fleet-wide rollout; show it once, above the machines.
  const rollout = plan.data?.map((row) => row.result?.rollout ?? row.rollout).find(Boolean);
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);
  const [workspace, setWorkspace] = useState("");
  const [node, setNode] = useState("");
  const workspaceRows = useQuery({
    queryKey: ["start-work", node],
    queryFn: () =>
      request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<{
        workspaces: { name: string }[];
      }>,
    enabled: !!node,
    retry: false,
  });
  async function act(packages = false) {
    setBusy(true);
    setStatus("");
    try {
      await request(
        "POST",
        packages ? "/owner/updates/packages" : "/owner/updates",
        packages ? { node, workspace } : { nodes: selected },
      );
      setStatus(
        packages
          ? "Workspace packages updated."
          : "Ready to review in Approvals. Every machine checks your passkey.",
      );
      await client.invalidateQueries({ queryKey: ["updates"] });
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section id="updates" aria-labelledby="updates-title">
      <div className="section-heading">
        <div>
          <h2 id="updates-title">Updates</h2>
          <p className="muted">Keep your garden growing.</p>
        </div>
        <Button variant="outline" disabled={plan.isFetching} onClick={() => void plan.refetch()}>
          Check now
        </Button>
      </div>
      <p>
        Review a release, approve once with your passkey, and update one machine at a time. Your hub goes
        last.
      </p>
      {plan.isPending && <p role="status">Checking machines…</p>}
      {plan.error && <p role="alert">Updates unavailable. {String(plan.error)}</p>}
      {rollout?.state && (
        <div className="update-rollout">
          <p>Rollout: {rolloutText(rollout.state)}</p>
          {rollout.error && <p role="alert">{rollout.error}</p>}
          {rollout.undo_failures?.map((error) => (
            <p role="alert" key={error}>
              {error}
            </p>
          ))}
        </div>
      )}
      <details>
        <summary>Choose machines</summary>
        <div className="update-machines">
          {plan.data?.map((row) => (
            <article className="update-machine" key={row.node}>
              <input
                type="checkbox"
                aria-label={row.name}
                disabled={!available.includes(row.node) || busy}
                checked={selected.includes(row.node)}
                onChange={(event) =>
                  setSelected(
                    event.target.checked ? [...selected, row.node] : selected.filter((id) => id !== row.node),
                  )
                }
              />
              <VegIcon name={row.name} />
              <div className="update-identity">
                <strong>{row.name}</strong>
                <p className="muted">
                  {machines.data?.find((m) => m.node === row.node)?.model ||
                    hardware.data?.find((m) => `node-${m.fingerprint?.slice(0, 58)}` === row.node)?.model ||
                    "Hardware details unavailable"}
                </p>
              </div>
              <div className="update-state">
                {row.error ? (
                  <p role="alert">{row.error}</p>
                ) : (
                  row.result && (
                    <>
                      <span>{row.result.current_version}</span>
                      <span className="state-pill">{updateStatus(row.result)}</span>
                      {!["available", "healthy"].includes(row.result.progress.state) && (
                        <p className="muted">{progressText(row.result.progress.state)}</p>
                      )}
                    </>
                  )
                )}
                {row.result?.progress.error && <p role="alert">{row.result.progress.error}</p>}
              </div>
            </article>
          ))}
        </div>
      </details>
      <div className="update-actions">
        <Button disabled={busy || selected.length === 0} onClick={() => void act()}>
          {selection === null ? "Update all machines" : "Update selected machines"}
        </Button>
        {release && (
          <a
            href={`https://github.com/ItsVej/VegetableOS/releases/tag/${encodeURIComponent(release)}`}
            target="_blank"
            rel="noreferrer"
          >
            Release notes ↗
          </a>
        )}
      </div>
      <p role="status">{status}</p>
      {status.startsWith("Ready") && <a href="/approvals/">Review update approval →</a>}
      <details>
        <summary>Update workspace packages (system refresh)</summary>
        <p>
          A checkpoint comes first. The signed system replaces the root disk and keeps /workspace. Active
          tasks must be stopped first.
        </p>
        <label>
          Machine
          <select
            value={node}
            onChange={(event) => {
              setNode(event.target.value);
              setWorkspace("");
            }}
          >
            <option value="">Choose a machine</option>
            {plan.data?.map((row) => (
              <option value={row.node} key={row.node}>
                {row.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Workspace
          <select value={workspace} onChange={(event) => setWorkspace(event.target.value)}>
            <option value="">Choose a workspace</option>
            {Array.isArray(workspaceRows.data?.workspaces) &&
              workspaceRows.data.workspaces.map((w) => (
                <option key={w.name} value={w.name}>
                  {w.name}
                </option>
              ))}
          </select>
        </label>
        <Button disabled={busy || !node || !workspace} onClick={() => void act(true)}>
          Update workspace packages (system refresh)
        </Button>
      </details>
    </section>
  );
}

export function updateStatus(result: NonNullable<UpdateRow["result"]>) {
  const states: Record<string, string> = {
    consumed: "Approval accepted",
    stage_undone: "Unstaged approval cleared",
    rollback_requested: "Rollback requested",
    undo_failed: "Needs inspection: staged image kept",
    staged: "Staged",
    restarting: "Restarting",
    healthy: "Healthy",
    rolled_back: "Rolled back",
    failed: "Failed",
  };
  return (
    states[result.progress.state] ??
    (result.available ? `Update available ${result.target.version}` : "Up to date")
  );
}
function progressText(state: string) {
  const text: Record<string, string> = {
    approved: "Approved; preparing the image.",
    consumed: "Approval accepted; waiting to stage.",
    stage_undone: "Unstaged approval cleared.",
    undo_failed: "Inspect the machine before rebooting or retrying.",
    staged: "Image ready for restart.",
    restarting: "Waiting for the machine to return.",
    rolled_back: "Previous image restored.",
    failed: "Update stopped. Review the machine before retrying.",
    rollback_requested: "Restoring the previous image.",
  };
  return text[state] ?? "Checking update progress.";
}
function rolloutText(state: string) {
  return (
    {
      staging: "preparing machines",
      applying: "restarting machines one at a time",
      applied: "finished",
      undoing: "stopped, undoing prepared machines",
      failed: "stopped",
      consume_refused: "approval refused by a machine",
    }[state] ?? state.replaceAll("_", " ")
  );
}
