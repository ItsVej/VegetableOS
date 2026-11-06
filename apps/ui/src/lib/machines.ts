import { useQuery } from "@tanstack/react-query";
import { request } from "./api";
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
