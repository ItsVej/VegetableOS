// Notification deep links scroll to their item once per link. Later refetches must not pull the owner back.
const scrolled = new Set<string>();

export function scrollToHashOnce(pattern: RegExp): void {
  const hash = location.hash;
  if (!pattern.test(hash) || scrolled.has(hash)) return;
  const target = document.getElementById(hash.slice(1));
  if (!target) return;
  scrolled.add(hash);
  target.scrollIntoView?.();
}

export function resetScrolledHashesForTests(): void {
  scrolled.clear();
}
