import { useQuery } from "@tanstack/react-query";
import { request } from "@/lib/api";
import { names } from "@/routes/adopt/-adopt";

type Node = { node: string; name: string; state: string };
export function Nodes() {
  const nodes = useQuery({
    queryKey: ["nodes"],
    queryFn: async () => {
      const value = await request("GET", "/owner/nodes");
      if (
        !Array.isArray(value) ||
        !value.every((n) => n && [n.node, n.name, n.state].every((v) => typeof v === "string"))
      )
        throw new Error("Machine listing unavailable");
      return value as Node[];
    },
    refetchInterval: 30000,
    retry: false,
  });
  return (
    <section aria-labelledby="nodes-title" id="nodes">
      <h2 id="nodes-title">Your garden</h2>
      <p>Each machine has its own place. Away machines keep their work until they return.</p>
      {nodes.isPending && <p role="status">Checking on your machines…</p>}
      {nodes.error && <p role="alert">Machines unavailable. Try again when the hub returns.</p>}
      {nodes.data?.length === 0 && <p>No machines here yet. Adopt a machine below to begin.</p>}
      <ul className="node-grid">
        {nodes.data?.map((n) => (
          <li key={n.node}>
            <span aria-hidden="true">
              {names.find((name) => name.split(" ")[0] === n.name)?.split(" ")[1] ?? "🌱"}
            </span>
            <h3>{n.name || "Unnamed machine"}</h3>
            <p>{n.state}</p>
            <small>{n.node}</small>
          </li>
        ))}
      </ul>
    </section>
  );
}
