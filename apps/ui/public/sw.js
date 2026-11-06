// Cache only the public shell, never owner APIs, credentials, or arbitrary responses.
const CACHE = "ui-shell-v1";
const ASSETS = []; // Filled from all emitted chunks at build time.
const SHELL = ["/", "/index.html", "/icon.svg", "/manifest.webmanifest"];
self.addEventListener("install", (event) =>
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE);
      await cache.addAll([...SHELL, ...ASSETS]);
    })(),
  ),
);
self.addEventListener("activate", (event) =>
  event.waitUntil(
    (async () => {
      for (const name of await caches.keys())
        if (name.startsWith("ui-shell-") && name !== CACHE) await caches.delete(name);
      await self.clients.claim();
    })(),
  ),
);
self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (
    event.request.method !== "GET" ||
    url.origin !== self.location.origin ||
    url.search ||
    url.pathname.startsWith("/owner")
  )
    return;
  if (event.request.mode === "navigate") {
    event.respondWith(fetch(event.request).catch(() => caches.match("/index.html")));
  } else if (SHELL.includes(url.pathname) || url.pathname.startsWith("/assets/")) {
    event.respondWith(caches.match(event.request).then((cached) => cached || fetch(event.request)));
  }
});

// Accept only locally defined destinations. Never display sender-provided operation text.
function pushLink(value) {
  return typeof value === "string" &&
    /^\/#(?:approvals-[a-f0-9]{64}|alert-[1-9][0-9]*|monitoring)$/.test(value)
    ? value
    : null;
}
self.addEventListener("push", (event) => {
  event.waitUntil(
    (async () => {
      let payload;
      try {
        payload = event.data.json();
      } catch {
        return;
      }
      const url = pushLink(payload?.url);
      if (!url) return;
      const title = url.startsWith("/#approvals-") ? "Approval needs attention" : "Fleet needs attention";
      await self.registration.showNotification(title, { data: { url }, icon: "/icon.svg" });
    })(),
  );
});
self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const url = pushLink(event.notification.data?.url);
  if (!url) return;
  // Clicking only navigates. No assertion, approval, or state-changing request.
  event.waitUntil(self.clients.openWindow(new URL(url, self.location.origin).href));
});
