import { useQuery } from "@tanstack/react-query";
import { type Pending, request } from "@/lib/api";
import { visibleText } from "@/lib/approval";

export type Machine = {
  node: string;
  name: string;
  state: string;
  model?: string;
  role?: string;
  member?: boolean;
};
export function useMachineNames() {
  const { data } = useQuery({
    queryKey: ["machine-names"],
    queryFn: () => request("GET", "/owner/nodes") as Promise<Machine[]>,
    retry: false,
  });
  return (node: string) =>
    visibleText((Array.isArray(data) ? data.find((n) => n?.node === node)?.name : undefined) || node, true);
}
export function requestedRecipe(op: Pending["operation"]): string | undefined {
  if (op.kind !== "change-set") return undefined;
  try {
    const diff: unknown = JSON.parse(op.parameters.canonical_diff ?? "null");
    if (diff && typeof diff === "object" && "recipe" in diff && typeof diff.recipe === "string")
      return visibleText(diff.recipe);
  } catch {
    /* The complete canonical value stays in Technical details. */
  }
  return undefined;
}
export function approvalTitle(op: Pending["operation"], name: string) {
  const recipe = requestedRecipe(op);
  if (recipe) return `Install ${recipe} on ${name}`;
  const titles: Record<string, string> = {
    "os-update": `Update garden to ${visibleText(op.parameters.version ?? "", true)}`,
    egress: `Allow outgoing traffic from ${visibleText(op.target, true)}`,
    publish: `${/^0+$/.test(op.parameters.new_head ?? "") ? "Delete" : /^0+$/.test(op.parameters.expected_head ?? "") ? "Create" : "Push to"} ${visibleText(op.parameters.branch ?? "", true).replace(/^refs\/(heads|tags)\//, "")} on ${visibleText(op.parameters.repo ?? "", true)}`,
    thaw: `Resume work on ${name}`,
    "clear-pause": `Resume ${visibleText(op.target, true)} on ${name}`,
    restore: `Restore workspace ${visibleText(op.target, true)}`,
    "rotate-owner": "Replace the owner passkey",
    "change-set": "Review requested changes",
    "workspace-delete": `Permanently delete ${op.parameters.windows === "true" ? "Windows workspace" : "workspace"} ${visibleText(op.target, true)}`,
    "workspace-create": `Create workspace ${visibleText(op.target, true)}`,
    "model-route": `Connect models on ${name}`,
    "remove-machine": `Remove ${name} from the fleet`,
    "return-machine": `Let ${visibleText(op.parameters.name ?? name, true)} back into the fleet`,
  };
  return titles[op.kind] ?? "Review this change";
}
export function VegIcon({ name }: { name: string }) {
  const paths: Record<string, string> = {
    carrot: "m14 5 5 5M16 3l1 3 4-1m-4 2 3-4M4 20 8 8c2-3 9 4 7 6L4 20Zm4-9 3 2m-5 2 2 2",
    corn: "M5 19 19 5M7 20c-5-4 0-10 5-14s11 1 6 6S11 24 7 20ZM8 9l7 7m-4-10 7 7M6 13l5 5M17 3l4 0v4",
    garlic: "M12 3v5M9 5h6M10 8C3 10 3 20 12 21c9-1 9-11 2-13m-3 1c-3 4-3 8 1 12m1-12c3 4 3 8-1 12",
    sprout: "M12 22v-9M12 16C3 16 3 8 3 8s9-1 9 8Zm0-4c0-9 9-9 9-9s1 9-9 9Z",
    leaf: "M4 20 17 7M5 17C0 7 11 3 21 3c0 11-4 19-14 15",
    pepper: "M12 7c0-3 3-5 5-4M12 8C3 3 2 15 6 20c3 3 7-3 9-6 7-8 4-10-3-6Z",
    pumpkin: "M12 7V3l4 1M12 8C2 3 1 21 9 21h6c8 0 7-18-3-13Zm0 0c-5 2-5 12 0 13 5-1 5-11 0-13",
    onion: "m9 3 3 5 3-5M12 8C9 11 4 12 4 16c0 7 16 7 16 0 0-4-5-5-8-8Zm0 0c-5 9-5 12 0 13 5-1 5-4 0-13",
    potato: "M6 5c6-6 18 4 14 11-3 7-17 6-18 0-1-5 2-6 4-11Zm1 4h.01M13 6h.01M16 14h.01M8 17h.01",
    tomato: "M12 7V3m-5 3 5 2 5-2M12 8C1 1 0 21 12 21S23 1 12 8Z",
    broccoli: "m9 15-1 6h8l-1-6M7 14C0 15 1 7 6 7 5 1 12 1 13 5c5-4 10 2 7 6 5 5-4 9-7 4-3 4-6 3-6-1Z",
    mushroom: "M3 13a9 9 0 0 1 18 0H3Zm7 0-1 8h6l-1-8M7 9h.01M12 6h.01M16 10h.01",
  };
  const safeName = (name || "").toLowerCase();
  const key =
    Object.keys(paths).find((k) => safeName.includes(k)) ?? (safeName.includes("wheat") ? "corn" : "sprout");
  return (
    <svg className="ic veg-icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={paths[key]} />
    </svg>
  );
}
