import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";

type Policy = { other_workspaces: boolean; local_network: boolean; internet: boolean };
const boxes = [
  [
    "other_workspaces",
    "Allow other workspaces",
    "A compromised workspace could attack other workspace VMs on this machine. SSH (22) remains blocked.",
  ],
  [
    "local_network",
    "Allow local network",
    "A compromised workspace could attack other devices on your private LAN. SSH and other device services are allowed. VegetableOS appliance and control addresses remain blocked.",
  ],
  [
    "internet",
    "Allow internet",
    "A compromised workspace could send data to the internet or attack public services. Public services and ports are allowed without per-domain approvals. VegetableOS appliance and control addresses remain blocked.",
  ],
] as const;
export function WorkspaceNetwork({ node, workspace }: { node: string; workspace: string }) {
  const id = useId();
  const client = useQueryClient();
  const key = ["workspace-network", node, workspace];
  const path = `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}/network`;
  const status = useQuery({
    queryKey: key,
    queryFn: async () => {
      const value = (await request("GET", path)) as { policy?: Policy };
      if (!value?.policy || boxes.some(([box]) => typeof value.policy?.[box] !== "boolean"))
        throw new Error("Invalid network settings");
      return { policy: value.policy };
    },
    retry: false,
  });
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  async function change(box: keyof Policy, enabled: boolean) {
    if (!status.data) return;
    if (
      !window.confirm(
        "Changing network settings stops this workspace and ends active agent sessions. Continue?",
      )
    )
      return;
    setBusy(true);
    try {
      await request("POST", path, { ...status.data.policy, [box]: enabled });
      setMessage("Network settings saved. Start the workspace again to continue.");
    } catch {
      setMessage("Network update could not be confirmed. Refresh before trying again.");
    } finally {
      await client.invalidateQueries({ queryKey: key });
      await client.invalidateQueries({ queryKey: ["start-work", node] });
      setBusy(false);
    }
  }
  return (
    <fieldset className="workspace-network" disabled={busy || !status.data}>
      <legend>Network</legend>
      <p>
        Each change applies as soon as you confirm it and stops this workspace. VegetableOS control services
        stay blocked.
      </p>
      {status.isPending && <p role="status">Loading network settings…</p>}
      {status.isError && <p role="alert">Network settings unavailable.</p>}
      {boxes.map(([box, label, warning]) => (
        <div key={box}>
          <label>
            <input
              type="checkbox"
              checked={status.data?.policy[box] ?? false}
              aria-describedby={`${id}-${box}`}
              onChange={(event) => void change(box, event.target.checked)}
            />{" "}
            {label}
          </label>
          <p id={`${id}-${box}`}>{warning}</p>
        </div>
      ))}
      {message && <p role="status">{message}</p>}
    </fieldset>
  );
}
