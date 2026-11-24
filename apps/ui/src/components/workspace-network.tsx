import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { request } from "@/lib/api";

export type NetworkPolicy = { other_workspaces: boolean; local_network: boolean; internet: boolean };
const boxes = [
  [
    "other_workspaces",
    "Allow other workspaces",
    "A compromised workspace could attack other workspaces on this machine. Peer SSH is allowed. VegetableOS control ports stay blocked.",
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
const networkPath = (node: string, workspace: string, kind?: "windows") =>
  `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}/network${kind ? "?kind=windows" : ""}`;

export function useWorkspaceNetwork(node: string, workspace: string, kind?: "windows") {
  return useQuery({
    queryKey: ["workspace-network", node, workspace, kind],
    queryFn: async () => {
      const value = (await request("GET", networkPath(node, workspace, kind))) as {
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

export function WorkspaceNetwork({
  node,
  workspace,
  kind,
  unattended,
}: {
  node: string;
  workspace: string;
  kind?: "windows";
  unattended?: boolean;
}) {
  const id = useId();
  const client = useQueryClient();
  const status = useWorkspaceNetwork(node, workspace, kind);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  async function change(box: keyof NetworkPolicy, enabled: boolean) {
    if (!status.data) return;
    if (
      !window.confirm(
        kind === "windows"
          ? "Changing network settings stops this workspace. If Windows fails to shut down, it will be forced off. Save your work before continuing."
          : "Changing network settings stops this workspace and ends active agent sessions. Continue?",
      )
    )
      return;
    setBusy(true);
    try {
      await request("POST", networkPath(node, workspace, kind), { ...status.data.policy, [box]: enabled });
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
      {kind === "windows" && internal && unattended && <p>Windows applies this address on first boot.</p>}
      {kind === "windows" && internal && (
        <details>
          <summary>Configure IPv4 inside Windows</summary>
          <p>
            If Windows asks for a driver, select the <code>NetKVM\w11\amd64</code> folder on the attached
            driver disc.
          </p>
          <p>
            Open the Incus console and run these commands in an elevated PowerShell window. Use the adapter
            name from <code>Get-NetAdapter</code> if it differs from <code>Ethernet</code>.
          </p>
          <p>
            If Windows first-run setup is waiting for a connection, press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+
            <kbd>F3</kbd> in the console to enter Audit Mode. Apply the settings there, then use the System
            Preparation Tool to reboot into first-run setup.
          </p>
          <pre>
            <code>{`$nic = "Ethernet"
New-NetIPAddress -InterfaceAlias $nic -IPAddress ${internal} -PrefixLength 32
New-NetRoute -InterfaceAlias $nic -DestinationPrefix 10.231.0.1/32 -NextHop 0.0.0.0
New-NetRoute -InterfaceAlias $nic -DestinationPrefix 0.0.0.0/0 -NextHop 10.231.0.1
Set-DnsClientServerAddress -InterfaceAlias $nic -ServerAddresses 1.1.1.1,9.9.9.9`}</code>
          </pre>
        </details>
      )}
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
