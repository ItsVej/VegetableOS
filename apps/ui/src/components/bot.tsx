import qrcode from "qrcode-generator";
import { useState } from "react";
import { request } from "@/lib/api";
import { Button } from "./ui/button";

type Agent = { id: string; role: string; delegates: string[] };
export function phoneUrl(host: string) {
  if (
    host.length > 253 ||
    !host.includes(".") ||
    host.split(".").some((label) => !/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label)) ||
    (/^\d+\.\d+\.\d+\.\d+$/.test(host) &&
      host.split(".").every((label) => String(Number(label)) === label && Number(label) <= 255))
  )
    throw new Error("Enter a public guest hostname");
  return `https://${host}/connect-phone`;
}
export function PhoneQr({ url }: { url: string }) {
  const qr = qrcode(0, "M");
  qr.addData(url);
  qr.make();
  const n = qr.getModuleCount();
  const cells: string[] = [];
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++) if (qr.isDark(y, x)) cells.push(`M${x + 4},${y + 4}h1v1h-1z`);
  return (
    <svg
      role="img"
      aria-label="Public Rakazo address QR"
      viewBox={`0 0 ${n + 8} ${n + 8}`}
      width="240"
      height="240"
    >
      <title>Public Rakazo address</title>
      <rect width="100%" height="100%" fill="white" />
      <path d={cells.join("")} fill="black" />
    </svg>
  );
}
export function Bot() {
  const [node, setNode] = useState("");
  const [host, setHost] = useState("");
  const [agents, setAgents] = useState<Agent[]>([
    { id: "lead", role: "Coordinate work and delegate reviews", delegates: ["reviewer"] },
    { id: "reviewer", role: "Review delegated work", delegates: [] },
  ]);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [url, setUrl] = useState("");
  async function submit(read: boolean) {
    setBusy(true);
    setMessage("");
    try {
      if (!node.trim()) throw Error("Choose a node");
      const result = await request(
        read ? "GET" : "POST",
        `/owner/nodes/${encodeURIComponent(node)}/bot`,
        read ? undefined : { guest_hostname: host, agents },
      );
      const data = result as {
        status?: string;
        request?: { revision?: number };
        requests?: { revision: number; configuration: { guest_hostname: string; agents: Agent[] } }[];
      };
      setMessage(
        data.requests
          ? data.requests
              .map(
                (r) =>
                  `Revision ${r.revision}: ${r.configuration.guest_hostname}, ${r.configuration.agents.length} agents — needs your passkey`,
              )
              .join("; ") || "No pending team configuration"
          : `${data.status ?? "pending_change_set"} — revision ${data.request?.revision ?? "pending"}, waiting for your passkey`,
      );
      if (!read) setUrl(phoneUrl(host));
    } catch (e) {
      setMessage(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section id="bot" aria-labelledby="bot-title">
      <h2 id="bot-title">Rakazo team</h2>
      <p>
        One persistent workspace, 4 cores and 8 GiB. Install and team changes need your passkey. Nothing is
        published by this request.
      </p>
      <details>
        <summary>Edit team</summary>
        <label>
          Bot node
          <input value={node} onChange={(e) => setNode(e.target.value)} />
        </label>
        <label>
          Guest hostname
          <input
            value={host}
            onChange={(e) => {
              setHost(e.target.value);
              setUrl("");
            }}
            placeholder="bot.example.net"
          />
        </label>
        {agents.map((agent, i) => (
          <fieldset key={i === 0 ? "first" : `agent-${i}`}>
            <legend>Agent {i + 1}</legend>
            <label>
              Agent name
              <input
                value={agent.id}
                onChange={(e) =>
                  setAgents(agents.map((a, j) => (j === i ? { ...a, id: e.target.value } : a)))
                }
              />
            </label>
            <label>
              Role
              <textarea
                value={agent.role}
                onChange={(e) =>
                  setAgents(agents.map((a, j) => (j === i ? { ...a, role: e.target.value } : a)))
                }
              />
            </label>
            <label>
              Delegate to (comma separated names)
              <input
                value={agent.delegates.join(",")}
                onChange={(e) =>
                  setAgents(
                    agents.map((a, j) =>
                      j === i
                        ? {
                            ...a,
                            delegates: e.target.value
                              .split(",")
                              .map((id) => id.trim())
                              .filter(Boolean),
                          }
                        : a,
                    ),
                  )
                }
              />
            </label>
            <Button
              variant="outline"
              disabled={agents.length === 1}
              onClick={() =>
                setAgents(
                  agents
                    .filter((_, j) => j !== i)
                    .map((a) => ({ ...a, delegates: a.delegates.filter((id) => id !== agent.id) })),
                )
              }
            >
              Remove agent {i + 1}
            </Button>
          </fieldset>
        ))}
        <Button
          disabled={agents.length >= 16}
          onClick={() =>
            setAgents([...agents, { id: `agent-${agents.length + 1}`, role: "", delegates: [] }])
          }
        >
          Add agent
        </Button>
        <Button disabled={busy} onClick={() => submit(false)}>
          Request install or team change
        </Button>
        <Button variant="outline" disabled={busy} onClick={() => submit(true)}>
          Team status
        </Button>
      </details>
      <p role="status">{message}</p>
      {url && (
        <div>
          <PhoneQr url={url} />
          <p>
            <a href={url}>{url}</a>
          </p>
          <p>
            Public address only. Available after approval and publication. Scan, copy the address into the
            stock app, then sign in with password or OIDC. One-scan sign-in is pending.
          </p>
        </div>
      )}
    </section>
  );
}
