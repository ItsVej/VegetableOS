/**
 * The in-app address a click on a plain link should go to, or undefined when the browser should
 * handle it: another site, a new tab, a download, a modified click, the owner API, or a target
 * on the page already shown.
 */
export function inAppHref(event: MouseEvent, here: Location = location): string | undefined {
  if (event.defaultPrevented || event.button !== 0) return undefined;
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return undefined;
  const anchor = event.target instanceof Element ? event.target.closest("a[href]") : null;
  if (!(anchor instanceof HTMLAnchorElement)) return undefined;
  if ((anchor.target && anchor.target !== "_self") || anchor.hasAttribute("download")) return undefined;
  if (anchor.getAttribute("href")?.startsWith("#")) return undefined;
  const url = new URL(anchor.href, here.href);
  if (url.origin !== here.origin || /^\/(owner|auth)(\/|$)/.test(url.pathname)) return undefined;
  return url.pathname + url.search + url.hash;
}

/**
 * Bring the element a link's #hash names into view and keep it there while the page loads around
 * it, as a fresh page load would. It lets go after two seconds or as soon as the owner scrolls,
 * taps or types, so later refreshes never pull them back.
 */
export function followHash(hash: string): () => void {
  const id = decodeURIComponent(hash.replace(/^#/, ""));
  if (!id || typeof ResizeObserver === "undefined") return () => {};
  const show = () => document.getElementById(id)?.scrollIntoView();
  const observer = new ResizeObserver(show);
  const events = ["wheel", "touchstart", "keydown", "pointerdown"];
  const stop = () => {
    observer.disconnect();
    clearTimeout(timer);
    for (const event of events) removeEventListener(event, stop);
  };
  const timer = setTimeout(stop, 2000);
  for (const event of events) addEventListener(event, stop, { passive: true });
  observer.observe(document.body);
  return stop;
}
