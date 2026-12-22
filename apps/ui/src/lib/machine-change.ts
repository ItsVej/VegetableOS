import type { Operation } from "./api";

/** What approving a change to the fleet's machines means, in the owner's words. */
export function machineChange(op: Operation, name: string): string | undefined {
  if (op.kind === "remove-machine")
    return `The fleet stops trusting ${name} at once, and it cannot come back without your passkey. Its workspaces stay on its disk, but Canopy no longer shows them. Before you sell it or give it away, erase its disk: it holds your work and SSH keys.`;
  return undefined;
}
