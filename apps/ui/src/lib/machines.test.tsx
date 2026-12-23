import { readFileSync } from "node:fs";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import type { Setup } from "@/components/start-work";
import { LOST_AFTER } from "./api";
import { useMachines, waitingOn } from "./machines";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
function Listing() {
  const machines = useMachines();
  return <p>{machines.error ? "Unavailable" : machines.data?.map((n) => n.name).join(",")}</p>;
}
it.each([null, {}, [{ node: "one", name: "Carrot" }], [{ node: 1, name: "Carrot", state: "Ready" }]])(
  "rejects malformed machine data: %j",
  async (value) => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => value }));
    const client = new QueryClient();
    render(
      <QueryClientProvider client={client}>
        <Listing />
      </QueryClientProvider>,
    );
    expect(await screen.findByText("Unavailable")).toBeVisible();
    expect(client.getQueryData(["nodes"])).toBeUndefined();
  },
);
it("stores validated machines under the shared key", async () => {
  const machines = [{ node: "one", name: "Carrot", state: "Ready" }];
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => machines }));
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <Listing />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Carrot")).toBeVisible();
  expect(client.getQueryData(["nodes"])).toEqual(machines);
});

it("gives a wait up as lost at the moment the hub lets a new request take its place", () => {
  // One number on both sides: otherwise Canopy offers a Start that the hub would not list.
  const hub = readFileSync("../../crates/veg-hub/src/api/lifecycle.rs", "utf8");
  expect(Number(/const LOST_AFTER: u64 = (\d+);/.exec(hub)?.[1])).toBe(LOST_AFTER);
  // The hub counted to the listing; this device counts on from there, by its own clock alone.
  const listing = (waited: number) => ({
    data: { operations: [{ workspace: "shop", action: "start", started_at: 1, waited }] } as Setup,
    dataUpdatedAt: 1_000_000,
  });
  const at = (seconds: number) => 1_000_000 + seconds * 1000;
  expect(waitingOn(listing(LOST_AFTER), "shop", "Stopped", at(0))).toBe("start");
  expect(waitingOn(listing(LOST_AFTER), "shop", "Stopped", at(1))).toBeUndefined();
  expect(waitingOn(listing(60), "shop", "Stopped", at(LOST_AFTER - 60))).toBe("start");
  expect(waitingOn(listing(60), "shop", "Stopped", at(LOST_AFTER - 59))).toBeUndefined();
  // A clock set back after the listing arrived takes nothing off the hub's own count.
  expect(waitingOn(listing(LOST_AFTER + 1), "shop", "Stopped", at(-600))).toBeUndefined();
  // A workspace that is not settled is still at it, however long.
  expect(waitingOn(listing(900), "shop", "Starting", at(900))).toBe("start");
});
