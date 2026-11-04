import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { useMachines } from "./machines";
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
