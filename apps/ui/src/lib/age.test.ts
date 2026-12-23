import { ago, span } from "./age";

it.each([
  [0, "just now"],
  [59_000, "just now"],
  [3 * 60_000, "3 min ago"],
  [60 * 60_000, "1 hour ago"],
  [5 * 3600_000, "5 hours ago"],
  [3 * 86400_000, "3 days ago"],
  [21 * 86400_000, "3 weeks ago"],
])("says how long ago %i ms was", (elapsed, text) => {
  expect(ago(1_000_000_000_000 - elapsed, 1_000_000_000_000)).toBe(text);
});
it("never reports a negative span when clocks disagree", () => {
  expect(span(-5000)).toBe("0 seconds");
  expect(ago(2000, 1000)).toBe("just now");
});
