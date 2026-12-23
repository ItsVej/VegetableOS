import type { Operation } from "./api";
import { visibleText } from "./approval";

/** What approving a change to the fleet's machines means, in the owner's words. */
export function machineChange(op: Operation, name: string): string | undefined {
  if (op.kind === "remove-machine")
    return `The fleet stops trusting ${name} at once, and it cannot come back without your passkey. Its workspaces stay on its disk, but Canopy no longer shows them. Before you sell it or give it away, erase its disk: it holds your work and SSH keys.`;
  // The model, the disk and the passkey it trusts are only known to the machine itself.
  if (op.kind === "return-machine")
    return `The fleet trusts ${visibleText(op.parameters.name ?? name, true)} again and it can use your models. Its workspaces are still on its disk and appear in Canopy again. The machine says that it is a ${visibleText(op.parameters.model ?? "unknown")} with disk ${visibleText(op.parameters.disk_serial ?? "unknown")}. If you removed it or do not recognise it, do not approve. If you replaced a lost passkey while it was away, run veg owner recover --finish once it is back.`;
  return undefined;
}
