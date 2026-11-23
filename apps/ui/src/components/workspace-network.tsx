import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";

export type NetworkPolicy = { other_workspaces: boolean; local_network: boolean; internet: boolean };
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
const networkPath = (node: string, workspace: string) =>
  `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}/network`;

export function useWorkspaceNetwork(node: string, workspace: string) {
  return useQuery({
    queryKey: ["workspace-network", node, workspace],
    queryFn: async () => {
      const value = (await request("GET", networkPath(node, workspace))) as {
        policy?: NetworkPolicy;
        internal_ipv4?: string;
      };
      if (!value?.policy || boxes.some(([box]) => typeof value.policy?.[box] !== "boolean"))
        throw new Error("Invalid network settings");
      return {
        policy: value.policy,
        internalIpv4: typeof value.internal_ipv4 === "string" ? value.internal_ipv4 : undefined,
      };
    },
    retry: false,
  });
}

export function NetworkAddresses({
  internal,
  publicAddress,
}: {
  internal: React.ReactNode;
  publicAddress: string;
}) {
  return (
    <dl className="facts facts-rows">
      <div>
        <dt>Internal IPv4 address</dt>
        <dd>{internal}</dd>
      </div>
      <div>
        <dt>Public IP address</dt>
        <dd>{publicAddress}</dd>
      </div>
    </dl>
  );
}

export function WorkspaceNetwork({ node, workspace }: { node: string; workspace: string }) {
  const id = useId();
  const client = useQueryClient();
  const status = useWorkspaceNetwork(node, workspace);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  async function change(box: keyof NetworkPolicy, enabled: boolean) {
    if (!status.data) return;
    if (
      !window.confirm(
        "Changing network settings stops this workspace and ends active agent sessions. Continue?",
      )
    )
      return;
    setBusy(true);
    try {
      await request("POST", networkPath(node, workspace), { ...status.data.policy, [box]: enabled });
      setMessage("Network settings saved. Start the workspace again to continue.");
    } catch {
      setMessage("Network update could not be confirmed. Refresh before trying again.");
    } finally {
      await client.invalidateQueries({ queryKey: ["workspace-network", node, workspace] });
      await client.invalidateQueries({ queryKey: ["start-work", node] });
      setBusy(false);
    }
  }
  const internal = status.data?.internalIpv4;
  return (
    <>
      <NetworkAddresses
        internal={internal ? <code>{internal}</code> : status.isPending ? "Checking…" : "Unavailable"}
        publicAddress="No dedicated public IP"
      />
      {status.data?.policy.internet && <p>Internet traffic uses the host machine’s network connection.</p>}
      <fieldset className="workspace-network" disabled={busy || !status.data}>
        <legend>Network access rules</legend>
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
    </>
  );
}
