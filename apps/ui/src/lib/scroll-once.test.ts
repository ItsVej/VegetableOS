import { afterEach, expect, it, vi } from "vitest";
import { resetScrolledHashesForTests, scrollToHashOnce } from "./scroll-once";

afterEach(() => {
  resetScrolledHashesForTests();
  history.replaceState(null, "", "/");
  document.body.innerHTML = "";
});

it("scrolls to a deep-linked item once, not on every refetch", () => {
  history.replaceState(null, "", "/#alert-42");
  const item = document.createElement("li");
  item.id = "alert-42";
  item.scrollIntoView = vi.fn();
  document.body.append(item);
  scrollToHashOnce(/^#alert-[1-9][0-9]*$/);
  scrollToHashOnce(/^#alert-[1-9][0-9]*$/);
  expect(item.scrollIntoView).toHaveBeenCalledTimes(1);
});

it("waits until the item exists and ignores other hashes", () => {
  history.replaceState(null, "", "/#alert-7");
  scrollToHashOnce(/^#alert-[1-9][0-9]*$/);
  const item = document.createElement("li");
  item.id = "alert-7";
  item.scrollIntoView = vi.fn();
  document.body.append(item);
  scrollToHashOnce(/^#approvals-[a-f0-9]{64}$/);
  expect(item.scrollIntoView).not.toHaveBeenCalled();
  scrollToHashOnce(/^#alert-[1-9][0-9]*$/);
  expect(item.scrollIntoView).toHaveBeenCalledTimes(1);
});
