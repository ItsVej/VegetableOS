import { type QueryClient, useQueries, useQuery } from "@tanstack/react-query";
import { LOST_AFTER, request } from "./api";
import type { Routing } from "@/components/account-routing";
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
      return (
        (value as Machine[])
          // The hub lists every machine it knows. One that is still asking to join, or that the
          // owner removed, is not in the garden: "Add a machine" shows the first, nothing the second.
          .filter((m) => m.member !== false || m.state === "Wants to come back")
          // The hub's own machine is the one the owner set up first: it goes first.
          .sort((a, b) => Number(b.role === "hub") - Number(a.role === "hub"))
      );
    },
    retry: false,
    refetchInterval: 30000,
  });
}

/** A machine the hub knows from its installer: waiting to join, or already in the garden. */
export type Joining = {
  fingerprint: string;
  public_key: number[];
  state: string;
  model: string;
  disk_serial: string;
  name: string;
  address: string | null;
};
export const adoptionQuery = {
  queryKey: ["adoption"],
  queryFn: () => request("GET", "/owner/adoption") as Promise<Joining[]>,
  retry: false,
};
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

/** With every machine heard from and nothing created anywhere, this is a first run. */
export function useFirstRun() {
  const machines = useMachines();
  const listings = useQueries({
    queries: (machines.data ?? []).map((machine) => startWorkQuery(machine.node)),
  });
  return (
    listings.length > 0 &&
    listings.every(
      ({ data }) =>
        Array.isArray(data?.workspaces) && !data.workspaces.length && !data.windows_pilots?.length,
    )
  );
}

export type Inventory = {
  routing?: Routing;
  accounts: { provider: string; name: string; health?: string; quota?: string }[];
  models: string[];
  models_available: boolean;
};
/** The provider accounts on the hub. Only the hub knows them: a member's relay runs without one. */
export const modelsQuery = {
  queryKey: ["models"],
  queryFn: async () => {
    const value = (await request("GET", "/owner/models")) as Inventory;
    if (!Array.isArray(value?.accounts) || !Array.isArray(value?.models))
      throw new Error("Accounts unavailable");
    return value;
  },
  refetchInterval: 30000,
  retry: false,
} as const;

/** What a machine measured, and what needs attention on it now. */
export const metricsQuery = (node: string) => ({
  queryKey: ["metrics", node],
  queryFn: () =>
    request("GET", `/owner/nodes/${encodeURIComponent(node)}/metrics`) as Promise<{
      points: { observed_at: number; metrics: Record<string, number> }[];
      workspaces: string[];
      alerts?: { id: number }[];
      active_alerts?: ActiveAlert[];
    }>,
  retry: false,
  refetchInterval: 60000,
});
export type ActiveAlert = { id: number; rule: string; workspace?: string };
/** An alert names a workspace as its machine does: a Linux one with "ws-" before its name. */
export const alertWorkspace = (alert: ActiveAlert) => alert.workspace?.replace(/^ws-/, "");

/**
 * The PC a machine runs inside, for one that `veg machine add` put on a PC its owner keeps using.
 * Such a machine is a virtual one: its disk serial says so, and its model names the PC.
 */
export function keptIn(machine: { model?: string; disk_serial?: string } | undefined) {
  if (!machine?.disk_serial?.startsWith("VEGPC-")) return undefined;
  return (machine.model ?? "").replace(/ \(inside [^)]*\)$/, "") || undefined;
}

/**
 * What this browser has asked a machine to do with a workspace and is still waiting for. The hub
 * lists the starts it waits on, but a machine on an older release answers nothing until it is
 * done. The page that asked still knows, and every screen reads it from here.
 */
export type Sent = Record<string, "start" | "stop" | "create">;
const NOTHING: Sent = {};
const sentKey = (node: string) => ["sent", node] as const;
export function useSent(node: string): Sent {
  // Never fetched: only `setSent` writes it.
  return (
    useQuery<Sent>({ queryKey: sentKey(node), queryFn: () => NOTHING, enabled: false, gcTime: Infinity })
      .data ?? NOTHING
  );
}
export function setSent(client: QueryClient, node: string, workspace: string, doing?: Sent[string]) {
  client.setQueryData<Sent>(sentKey(node), (was = NOTHING) => {
    const { [workspace]: _, ...rest } = was;
    return doing ? { ...rest, [workspace]: doing } : rest;
  });
}
/**
 * A create that did not end in a workspace. The form says why while it is open, the machine's
 * list otherwise. A refusal stays until it has been read; when nobody answered (`unknown`) the
 * workspace may still appear, and the list settles that by itself.
 */
export type RefusedCreate = { name: string; why: string; unknown: boolean };
const refusedKey = (node: string) => ["create-refused", node] as const;
export function useRefusedCreate(node: string) {
  return (
    useQuery<RefusedCreate | null>({
      queryKey: refusedKey(node),
      queryFn: () => null,
      enabled: false,
      gcTime: Infinity,
    }).data ?? undefined
  );
}
export function setRefusedCreate(client: QueryClient, node: string, refused: RefusedCreate | null = null) {
  client.setQueryData<RefusedCreate | null>(refusedKey(node), refused);
}

/**
 * The start or stop a workspace's machine is still at, as the hub lists it. The hub keeps a wait
 * for fifteen minutes, also when the machine restarted midway and will never answer. Past the
 * longest start seen (about four minutes), a workspace its machine reports as settled is the
 * owner's again.
 *
 * The hub counts the seconds itself, so this device's clock is never compared with the hub's.
 * A listing that could not be refreshed keeps the count it came with, so its own age is added:
 * a machine that died midway is not "starting" for as long as it stays away. Both ends of that
 * age are this device's clock.
 */
export function waitingOn(
  listing: { data?: Setup | undefined; dataUpdatedAt: number },
  name: string,
  state: string | undefined,
  now: number,
) {
  const listed = listing.data?.operations?.find((operation) => operation.workspace === name);
  if (!listed) return undefined;
  const settled = state === "Running" || state === "Stopped";
  const waited = listed.waited + Math.max(0, now - listing.dataUpdatedAt) / 1000;
  return settled && waited > LOST_AFTER ? undefined : listed.action;
}
