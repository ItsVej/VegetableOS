import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { request } from "@/lib/api";
import { Button } from "@/components/ui/button";
export type AccessPair = {
  source: string;
  target: string;
  timeout_seconds: number;
  output_bytes: number;
  calls_per_minute: number;
  concurrency: number;
};
// Compute reach from the policy being reviewed, including unsaved edits.
export function workspaceReach(pairs: AccessPair[], source: string): string[] {
  const seen = new Set([source]);
  const queue = [source];
  for (let i = 0; i < queue.length; i++) {
    for (const pair of pairs) {
      if (pair.source === queue[i] && !seen.has(pair.target)) {
        seen.add(pair.target);
        queue.push(pair.target);
      }
    }
  }
  return queue.slice(1).sort();
}
export const accessWarning =
  "Agents in the source get everything the target can do. That includes its task token (model access and budget, tenant tools, outgoing workspace permissions), its approved egress and T3 sign-in, and its files and any credentials stored in it. Access chains: A → B plus B → C lets A reach C.";
const blank: AccessPair = {
  source: "",
  target: "",
  timeout_seconds: 60,
  output_bytes: 8192,
  calls_per_minute: 5,
  concurrency: 1,
};
export function WorkspaceAccess({ node }: { node: string }) {
  const client = useQueryClient();
  const path = `/owner/nodes/${encodeURIComponent(node)}/workspace-access`;
  const status = useQuery({
    queryKey: ["workspace-access", node],
    queryFn: () =>
      request("GET", path) as Promise<{
        policy: { pairs: AccessPair[] };
        activity: Record<string, unknown>[];
      }>,
    retry: false,
    refetchInterval: 10000,
  });
  const [draft, setDraft] = useState<AccessPair[] | null>(null);
  const [pair, setPair] = useState(blank);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const pairs = draft ?? status.data?.policy?.pairs ?? [];
  async function prepare() {
    setBusy(true);
    try {
      await request("POST", path, { pairs });
      await client.invalidateQueries({ queryKey: ["approvals"] });
      setMessage(
        "Review Workspace access in Approvals. Your passkey approves all pairs and limits together.",
      );
    } catch {
      setMessage("Workspace access could not be prepared. No permission was granted.");
    } finally {
      setBusy(false);
    }
  }
  const workspacesQuery = useQuery({
    queryKey: ["start-work", node],
    queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`),
    enabled: !!node,
    retry: false,
  });
  const existingWorkspaces: string[] = Array.isArray(
    (workspacesQuery.data as { workspaces?: { name: string }[] })?.workspaces,
  )
    ? (workspacesQuery.data as { workspaces: { name: string }[] }).workspaces.map((w) => w.name)
    : [];
  return (
    <section aria-labelledby={`access-title-${node}`} className="workspace-access">
      <h3 id={`access-title-${node}`}>Workspace access</h3>
      <p>
        Standing pairs grant agents in the source workspace permission to run commands in the target workspace
        on this machine. Every command is audited.
      </p>
      <p>{accessWarning}</p>
      {draft !== null && <p>Reach below reflects your draft; review and approve it to apply changes.</p>}
      {[...new Set(pairs.map((p) => p.source))].sort().map((source) => (
        <p key={`reach:${source}`}>
          {source} can reach (directly or through other workspaces):{" "}
          {workspaceReach(pairs, source).join(", ")}.
        </p>
      ))}
      {status.isPending && <p>Loading permissions…</p>}
      {status.error && <p role="alert">Workspace access unavailable.</p>}
      {!pairs.length && status.data && (
        <p>
          <span>No standing permissions.</span> Workspaces are isolated; no cross-workspace commands are
          permitted.
        </p>
      )}
      <ul>
        {pairs.map((p, i) => (
          <li key={`${p.source}:${p.target}`}>
            <p>
              Agents in {p.source} can run any command as ubuntu in {p.target}.
            </p>
            <p>
              {p.timeout_seconds} seconds · {p.output_bytes} output bytes · {p.calls_per_minute} calls/minute
              · 1 command at a time (node-wide)
            </p>
            <Button
              onClick={() => {
                setPair(p);
                setDraft(pairs.filter((_, n) => n !== i));
              }}
            >
              Edit {p.source} to {p.target}
            </Button>
            <Button onClick={() => setDraft(pairs.filter((_, n) => n !== i))}>
              Remove {p.source} to {p.target}
            </Button>
          </li>
        ))}
      </ul>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (
            pair.source === pair.target ||
            pairs.some((p) => p.source === pair.source && p.target === pair.target)
          ) {
            setMessage("Choose a distinct directed pair.");
            return;
          }
          setDraft([...pairs, pair]);
          setPair(blank);
        }}
      >
        <label>
          Source workspace
          <input
            required
            pattern="ws-[a-z][a-z0-9-]*"
            list={`source-workspaces-${node}`}
            value={pair.source}
            onChange={(e) => setPair({ ...pair, source: e.target.value })}
          />
          <datalist id={`source-workspaces-${node}`}>
            {existingWorkspaces.map((w) => (
              <option key={w} value={w}>
                {w}
              </option>
            ))}
          </datalist>
        </label>
        <label>
          Target workspace
          <input
            required
            pattern="ws-[a-z][a-z0-9-]*"
            list={`target-workspaces-${node}`}
            value={pair.target}
            onChange={(e) => setPair({ ...pair, target: e.target.value })}
          />
          <datalist id={`target-workspaces-${node}`}>
            {existingWorkspaces.map((w) => (
              <option key={w} value={w}>
                {w}
              </option>
            ))}
          </datalist>
        </label>
        <label>
          Timeout seconds
          <input
            type="number"
            required
            min={1}
            max={900}
            value={pair.timeout_seconds}
            onChange={(e) => setPair({ ...pair, timeout_seconds: Number(e.target.value) })}
          />
        </label>
        <label>
          Output bytes
          <input
            type="number"
            required
            min={1}
            max={8192}
            value={pair.output_bytes}
            onChange={(e) => setPair({ ...pair, output_bytes: Number(e.target.value) })}
          />
        </label>
        <label>
          Calls per minute
          <input
            type="number"
            required
            min={1}
            max={30}
            value={pair.calls_per_minute}
            onChange={(e) => setPair({ ...pair, calls_per_minute: Number(e.target.value) })}
          />
        </label>
        <Button type="submit" disabled={!status.data || busy}>
          Add pair
        </Button>
      </form>
      <Button disabled={!status.data || busy || draft === null} onClick={prepare}>
        Review all changes with passkey
      </Button>
      <p role="status">{message}</p>
      <h4>Recent activity</h4>
      <ul>
        {status.data?.activity?.map((event) => (
          <li key={`${String(event.call_id)}:${String(event.phase)}`}>
            <code>{JSON.stringify(event)}</code>
          </li>
        ))}
      </ul>
    </section>
  );
}
