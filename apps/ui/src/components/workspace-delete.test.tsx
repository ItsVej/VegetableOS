import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { WorkspaceDelete } from "./workspace-delete";
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
function setup() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WorkspaceDelete node="one" name="demo" />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Delete demo" }));
  return screen.getByRole("textbox");
}
it("focuses the exact-name input and restores focus on cancel", () => {
  const input = setup();
  expect(input).toHaveFocus();
  expect(input).toHaveAttribute("autocapitalize", "none");
  expect(input).toHaveAttribute("autocorrect", "off");
  expect(input).toHaveAttribute("spellcheck", "false");
  expect(input).toHaveAttribute("autocomplete", "off");
  fireEvent.click(screen.getByRole("button", { name: "Cancel deletion" }));
  expect(screen.getByRole("button", { name: "Delete demo" })).toHaveFocus();
});
it.each([409, 502])("announces a prepare failure without linking Approvals (%s)", async (status) => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({ ok: false, status, text: async () => "Frost is active. Thaw first." }),
  );
  const input = setup();
  const alert = screen.getByRole("alert");
  const live = screen.getByRole("status");
  fireEvent.change(input, { target: { value: "demo" } });
  fireEvent.click(screen.getByRole("button", { name: "Prepare permanent deletion" }));
  expect(
    await screen.findByText(
      status === 409
        ? "Frost is active. Thaw first."
        : "Deletion could not be prepared. Check the machine and try again.",
    ),
  ).toBe(alert);
  expect(screen.getByRole("status")).toBe(live);
  expect(live).toBeEmptyDOMElement();
  expect(live).toHaveClass("empty:m-0", "empty:p-0");
  expect(alert).toHaveClass("empty:m-0", "empty:p-0");
  expect(screen.queryByRole("link", { name: "Open Approvals" })).not.toBeInTheDocument();
});

it("requires the case-sensitive name, prepares the exact request and returns focus", async () => {
  const fetcher = vi.fn().mockResolvedValue({ ok: true, json: async () => ({}) });
  vi.stubGlobal("fetch", fetcher);
  const input = setup();
  const approve = screen.getByRole("button", { name: "Prepare permanent deletion" });
  expect(approve).toBeDisabled();
  fireEvent.change(input, { target: { value: "DEMO" } });
  expect(approve).toBeDisabled();
  expect(screen.getByText(/case-sensitive/)).toBeVisible();
  expect(fetcher).not.toHaveBeenCalled();
  fireEvent.change(input, { target: { value: "demo" } });
  expect(approve).toBeEnabled();
  fireEvent.click(approve);
  expect(await screen.findByText(/Review permanent deletion in Approvals/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Delete demo" })).toHaveFocus();
  expect(fetcher).toHaveBeenCalledWith(
    "/owner/nodes/one/workspace-delete",
    expect.objectContaining({ method: "POST", body: JSON.stringify({ workspace: "demo" }) }),
  );
});
