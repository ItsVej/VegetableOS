import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { AccountRouting } from "./account-routing";
import { request } from "@/lib/api";
vi.mock("@/lib/api", () => ({ request: vi.fn() }));
it("saves native affinity preferences without a passkey and keeps fields configurable", async () => {
  vi.mocked(request).mockResolvedValue({ active: true });
  const saved = vi.fn().mockResolvedValue(undefined);
  render(
    <AccountRouting
      settings={{ enabled: true, subagents: true, ttl_minutes: 60, rebind_on: "quota" }}
      disabled={false}
      onSaved={saved}
    />,
  );
  // Folded away until asked for, with the current setting said in one line.
  expect(screen.getByText("Each conversation stays on one account for 60 min")).toBeVisible();
  expect(screen.getByText("Save routing settings")).not.toBeVisible();
  fireEvent.click(screen.getByRole("heading", { name: "Account routing" }));
  expect(screen.getByLabelText("Keep conversations on the same account")).toBeChecked();
  fireEvent.change(screen.getByLabelText("Keep account binding (minutes)"), { target: { value: "120" } });
  fireEvent.click(screen.getByLabelText("Subagents use their parent’s account"));
  fireEvent.click(screen.getByText("Save routing settings"));
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("POST", "/owner/models/routing", {
      enabled: true,
      subagents: false,
      ttl_minutes: 120,
      rebind_on: "quota",
    }),
  );
  expect(await screen.findByText("Routing settings saved.")).toBeVisible();
  expect(saved).toHaveBeenCalled();
});

it("can disable affinity after clearing the now-inactive retention field", async () => {
  vi.mocked(request).mockResolvedValue({ active: true });
  render(
    <AccountRouting
      settings={{ enabled: true, subagents: true, ttl_minutes: 60, rebind_on: "quota" }}
      disabled={false}
      onSaved={vi.fn().mockResolvedValue(undefined)}
    />,
  );
  fireEvent.change(screen.getByLabelText("Keep account binding (minutes)"), { target: { value: "" } });
  fireEvent.click(screen.getByLabelText("Keep conversations on the same account"));
  fireEvent.click(screen.getByText("Save routing settings"));
  await waitFor(() =>
    expect(request).toHaveBeenLastCalledWith("POST", "/owner/models/routing", {
      enabled: false,
      subagents: true,
      ttl_minutes: 60,
      rebind_on: "quota",
    }),
  );
});
