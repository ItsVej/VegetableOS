import { useMachines } from "@/lib/machines";
import { useEffect, useState } from "react";
import { Workspaces } from "./nodes";

export function WorkspacesOverview() {
  const nodes = useMachines();
  // One create form open at a time: the node id of the machine whose form is open.
  const [openForm, setOpenForm] = useState<string | null>(null);
  // An old GitHub callback lands here without a saved return path; open the hub's form so
  // StartWork can consume it.
  useEffect(() => {
    if (!["github_callback", "github_installed"].some((key) => new URLSearchParams(location.search).has(key)))
      return;
    const hub = nodes.data?.find((machine) => machine.role === "hub");
    if (hub) setOpenForm(hub.node);
  }, [nodes.data]);
  return (
    <main className="workspaces-overview">
      <header className="page-head">
        <div>
          <h1>Workspaces</h1>
          <p className="subtitle">A private computer for each project. Open one to connect T3 Code.</p>
        </div>
      </header>
      {nodes.isPending && <p role="status">Checking machines…</p>}
      {nodes.error && <p role="alert">Machines unavailable. Try again when the hub returns.</p>}
      {nodes.data?.length === 0 && <p>No machines or workspaces yet. Add a machine in Settings to begin.</p>}
      {nodes.data?.map((machine) => (
        <Workspaces
          key={machine.node}
          node={machine.node}
          machine={machine.name || machine.node}
          headingLevel={2}
          newWorkspace
          createOpen={openForm === machine.node}
          onCreate={() => setOpenForm(machine.node)}
          onCloseCreate={() => setOpenForm(null)}
        />
      ))}
    </main>
  );
}
