import { ago, span, when } from "./age";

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
it("names an instant the way the reader's locale does, and no longer than it needs", () => {
  const now = new Date(2026, 10, 2, 18, 0).getTime();
  const clock = (date: Date) => date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const earlier = new Date(2026, 10, 2, 10, 14);
  expect(when(earlier.getTime(), now)).toBe(clock(earlier));
  const lastWeek = new Date(2026, 9, 26, 10, 14);
  expect(when(lastWeek.getTime(), now)).toBe(
    `${lastWeek.toLocaleDateString([], { day: "numeric", month: "short" })}, ${clock(lastWeek)}`,
  );
  // Seconds and a numeric month are what made "11/2/2026, 10:14:00 AM" read like a log line.
  expect(when(lastWeek.getTime(), now)).not.toMatch(/:\d\d:\d\d|\d\/\d/);
  expect(when(new Date(2025, 1, 11, 10, 14).getTime(), now)).toContain("2025");
});
