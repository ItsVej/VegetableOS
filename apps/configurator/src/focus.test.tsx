import { act, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, it } from "vitest";
import { useFocusWhenIdle } from "./app";

let api: { setBusy: (b: boolean) => void; focus: (id: string) => void } | undefined;
function Harness() {
  const [busy, setBusy] = useState(false);
  const focus = useFocusWhenIdle(busy);
  api = { setBusy, focus };
  return (
    <fieldset disabled={busy}>
      <input aria-label="first" id="first" />
      <input aria-label="second" id="second" />
    </fieldset>
  );
}

it("focuses only once the form is enabled, and never re-applies an old request", () => {
  render(<Harness />);
  const first = screen.getByLabelText("first");
  const second = screen.getByLabelText("second");
  // Requested while busy: nothing moves until busy clears.
  act(() => api?.setBusy(true));
  act(() => api?.focus("first"));
  expect(first).not.toHaveFocus();
  act(() => api?.setBusy(false));
  expect(first).toHaveFocus();
  // The owner moves on; a later busy cycle with no new request must not pull focus back.
  act(() => second.focus());
  act(() => api?.setBusy(true));
  act(() => api?.setBusy(false));
  expect(second).toHaveFocus();
  // A repeat request for the same id applies again.
  act(() => api?.focus("first"));
  expect(first).toHaveFocus();
});
