import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { useMachineNames } from "./vegetables";

function Names() {
  const name = useMachineNames();
  return (
    <p>
      {name("node-a")} / {name("node-\u202E")}
    </p>
  );
}

it("escapes unsigned display names and fallback IDs before approval presentation", () => {
  const client = new QueryClient();
  client.setQueryData(["nodes"], [{ node: "node-a", name: "Carrot\u202E\u200B", state: "Ready" }]);
  render(
    <QueryClientProvider client={client}>
      <Names />
    </QueryClientProvider>,
  );
  expect(screen.getByText(String.raw`Carrot\u{202E}\u{200B} / node-\u{202E}`)).toBeVisible();
  cleanup();
});
