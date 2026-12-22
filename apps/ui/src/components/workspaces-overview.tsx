import { useQueries, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/lib/api";
import { startWorkQuery, useMachines } from "@/lib/machines";
import { Workspaces } from "./nodes";
import { Icon } from "./shell";

export function WorkspacesOverview() {
  const nodes = useMachines();
  // One create form open at a time: the node id of the machine whose form is open.
  const [openForm, setOpenForm] = useState<string | null>(null);
  // The same listings the machines below read. With every machine heard from and nothing
  // created anywhere, this is a first run.
  const listings = useQueries({ queries: (nodes.data ?? []).map((machine) => startWorkQuery(machine.node)) });
  const firstRun =
    listings.length > 0 &&
    listings.every(
      ({ data }) =>
        Array.isArray(data?.workspaces) && !data.workspaces.length && !data.windows_pilots?.length,
    );
  return (
    <main className="workspaces-overview">
      <header className="page-head">
        <div>
          <h1>Workspaces</h1>
          <p className="subtitle">A private computer for each project. Open one to connect T3 Code.</p>
        </div>
      </header>
      <PendingApprovals />
      {nodes.isPending && <p role="status">Checking machines…</p>}
      {nodes.error && !nodes.data && (
        <p role="alert">Machines unavailable. Try again when the hub returns.</p>
      )}
      {nodes.data?.length === 0 && <p>No machines or workspaces yet. Add a machine in Settings to begin.</p>}
      {nodes.data?.map((machine) => (
        <Workspaces
          key={machine.node}
          node={machine.node}
          machine={machine.name || machine.node}
          headingLevel={2}
          newWorkspace
          firstRun={firstRun && machine.role === "hub"}
          createOpen={openForm === machine.node}
          onCreate={() => setOpenForm(machine.node)}
          onCloseCreate={() => setOpenForm(null)}
        />
      ))}
    </main>
  );
}

/** Reads the shell's approval queue from the cache, so the overview adds no request of its own. */
function PendingApprovals() {
  // Observes the shell's ["approvals"] query without fetching on its own.
  const queue = useQuery({ queryKey: ["approvals"], queryFn: api.queue, enabled: false });
  const count = Array.isArray(queue.data) ? queue.data.length : 0;
  if (!count) return null;
  return (
    <a className="approvals-callout" href="/settings/approvals">
      <span className="count" aria-hidden="true">
        {count}
      </span>
      <span>
        <strong>{count === 1 ? "1 request is" : `${count} requests are`} waiting for your passkey.</strong>{" "}
        <span>Review what will change before a machine acts.</span>
      </span>
      <span className="go" aria-hidden="true">
        Review
        <Icon name="arrow-right" />
      </span>
    </a>
  );
}
