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
    // A proxy in front of a hub that is off answers 502 or above. Canopy then opens and says so.
    event.respondWith(
      fetch(event.request).then(
        (response) =>
          response.status >= 502 ? caches.match("/index.html").then((shell) => shell || response) : response,
        () => caches.match("/index.html"),
      ),
    );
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
const HUB = {
  down: [
    "Your hub is not answering",
    "Check its power and network. If Canopy still works, check your other machines.",
  ],
  back: ["Your hub is back", "It is answering again."],
};
self.addEventListener("push", (event) => {
  event.waitUntil(
    (async () => {
      let payload;
      try {
        payload = event.data.json();
      } catch {
        // Show something anyway: browsers may drop a subscription that receives silent messages.
      }
      const url = pushLink(payload?.url) ?? "/#monitoring";
      const options = { data: { url }, icon: "/icon.svg" };
      const hub = Object.hasOwn(HUB, payload?.hub) ? payload.hub : null;
      if (hub) {
        // Every machine reports the hub. Make one notification of it, and a sound only for news.
        const shown = await self.registration.getNotifications({ tag: "hub" });
        const [title, body] = HUB[hub];
        const renotify = shown.every((notification) => notification.data?.hub !== hub);
        return self.registration.showNotification(title, {
          ...options,
          body,
          data: { url, hub },
          tag: "hub",
          renotify,
        });
      }
      const title = url.startsWith("/#approvals-") ? "Approval needs attention" : "Fleet needs attention";
      return self.registration.showNotification(title, options);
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
