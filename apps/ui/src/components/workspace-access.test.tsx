import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { WorkspaceAccess } from "./workspace-access";
const request = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({ request }));
test("edits directed permissions and queues one approval for the whole policy", async () => {
  request.mockImplementation((method: string) =>
    Promise.resolve(method === "GET" ? { policy: { pairs: [] }, activity: [] } : {}),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceAccess node="one" />
    </QueryClientProvider>,
  );
  await screen.findByText("No standing permissions.");
  fireEvent.change(screen.getByLabelText("Source workspace"), { target: { value: "ws-a" } });
  fireEvent.change(screen.getByLabelText("Target workspace"), { target: { value: "ws-b" } });
  fireEvent.click(screen.getByRole("button", { name: "Add pair" }));
  expect(screen.getByText("Agents in ws-a can run any command as ubuntu in ws-b.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Review all changes with passkey" }));
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("POST", "/owner/nodes/one/workspace-access", {
      pairs: [
        {
          source: "ws-a",
          target: "ws-b",
          timeout_seconds: 60,
          output_bytes: 8192,
          calls_per_minute: 5,
          concurrency: 1,
        },
      ],
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Remove ws-a to ws-b" }));
  expect(screen.queryByText("Agents in ws-a can run any command as ubuntu in ws-b.")).toBeNull();
});

test("shows transitive reach from draft edits and terminates cycles", async () => {
  const pair = (source: string, target: string) => ({
    source,
    target,
    timeout_seconds: 60,
    output_bytes: 8192,
    calls_per_minute: 5,
    concurrency: 1,
  });
  request.mockResolvedValue({
    policy: {
      pairs: [pair("ws-a", "ws-b"), pair("ws-b", "ws-c"), pair("ws-c", "ws-a"), pair("ws-x", "ws-y")],
    },
    activity: [],
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceAccess node="two" />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText("ws-a can reach (directly or through other workspaces): ws-b, ws-c."),
  ).toBeVisible();
  expect(screen.getByText(/everything the target can do/)).toHaveTextContent(
    "model access and budget, tenant tools",
  );
  fireEvent.click(screen.getByRole("button", { name: "Remove ws-b to ws-c" }));
  expect(screen.getByText("ws-a can reach (directly or through other workspaces): ws-b.")).toBeVisible();
  expect(screen.getByText(/Reach below reflects your draft/)).toBeVisible();
  expect(screen.getByText("ws-x can reach (directly or through other workspaces): ws-y.")).toBeVisible();
});
