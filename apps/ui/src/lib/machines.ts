import { useQuery } from "@tanstack/react-query";
import { request } from "./api";
import type { Setup } from "@/components/start-work";
import type { Machine } from "@/components/vegetables";
export function useMachines() {
  return useQuery({
    queryKey: ["nodes"],
    queryFn: async () => {
      const value = await request("GET", "/owner/nodes");
      if (
        !Array.isArray(value) ||
        !value.every((n) => n && [n.node, n.name, n.state].every((v) => typeof v === "string"))
      )
        throw new Error("Machine listing unavailable");
      return value as Machine[];
    },
    retry: false,
    refetchInterval: 30000,
  });
}

/**
 * A machine's workspaces and setup state. Every screen reads it through this one definition, so
 * they share a single request and poll closely while the machine is at work on a workspace:
 * that is how a slow start is followed to its end from any screen, and after a reload.
 */
export const startWorkQuery = (node: string) => ({
  queryKey: ["start-work", node],
  queryFn: () => request("GET", `/owner/nodes/${encodeURIComponent(node)}/start-work`) as Promise<Setup>,
  retry: false,
  refetchInterval: (query: { state: { data?: Setup | undefined } }) =>
    query.state.data?.operations?.length || query.state.data?.workspace_status?.state === "in progress"
      ? 3000
      : 30000,
});
