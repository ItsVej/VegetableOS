import { useMachines } from "@/lib/machines";
import { StartWork } from "./start-work";
import { Workspaces } from "./nodes";
export function WorkspacesOverview() {
  const nodes = useMachines();
  return (
    <main className="workspaces-overview">
      <h1>Workspaces</h1>
      <p className="subtitle">Your workspaces across all machines.</p>
      <StartWork compact />
      {nodes.isPending && <p role="status">Checking machines…</p>}
      {nodes.error && <p role="alert">Machines unavailable. Try again when the hub returns.</p>}
      {nodes.data?.length === 0 && <p>No machines or workspaces yet. Add a machine in Settings to begin.</p>}
      {nodes.data?.map((machine) => (
        <Workspaces
          key={machine.node}
          node={machine.node}
          machine={machine.name || machine.node}
          headingLevel={2}
          compact
        />
      ))}
    </main>
  );
}
