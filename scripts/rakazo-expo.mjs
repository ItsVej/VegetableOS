// Execute the patched upstream Expo POST with its real package fetch and dispatcher.
// Called by test_runtime.py after digest-pinned source extraction and hardening.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import http from "node:http";
import { stripTypeScriptTypes } from "node:module";
import net from "node:net";
import { runInNewContext } from "node:vm";
import { ProxyAgent } from "undici";

const root = process.argv[2];
const read = (file) => readFileSync(`${root}/packages/adapters/src/${file}`, "utf8");
// Load upstream's wrapper unchanged except for resolving the package in this repo.
const helper = stripTypeScriptTypes(read("undici-fetch.ts")).replace(
  'from "undici"',
  `from ${JSON.stringify(import.meta.resolve("undici"))}`,
);
const { dispatcherFetch } = await import(`data:text/javascript,${encodeURIComponent(helper)}`);
const text = read("expo-push.ts");
assert.match(text, /import \{ dispatcherFetch \} from "\.\/undici-fetch.js"/);
const dispatcher = text.match(/const expoDispatcher = .*;/)[0];
const post = text.slice(text.indexOf("async function postToExpo("), text.indexOf("function capped("));
const requests = [];
const sockets = new Set();
const proxy = http.createServer();
proxy.on("connect", (req, socket, head) => {
  assert.equal(req.url, "expo.test:80");
  const target = net.connect(origin.address().port, "127.0.0.1", () => {
    socket.write("HTTP/1.1 200 Connection Established\r\n\r\n");
    target.write(head);
    socket.pipe(target).pipe(socket);
  });
  for (const peer of [socket, target]) {
    sockets.add(peer);
    peer.on("close", () => sockets.delete(peer));
  }
});
const origin = http.createServer((req, res) => {
  let body = "";
  req.on("data", (chunk) => {
    body += chunk;
  });
  req.on("end", () => {
    requests.push({ path: req.url, method: req.method, body: JSON.parse(body) });
    res.writeHead(200, { "content-type": "application/json" });
    res.end('{"data":[]}');
  });
});
await new Promise((resolve) => origin.listen(0, "127.0.0.1", resolve));
await new Promise((resolve) => proxy.listen(0, "127.0.0.1", resolve));
const context = {
  // Production HTTPS always tunnels. Force CONNECT for the plaintext test origin,
  // keeping real Undici transport without weakening production TLS verification.
  ProxyAgent: class extends ProxyAgent {
    constructor(uri) {
      super({ uri, proxyTunnel: true });
    }
  },
  dispatcherFetch,
  AbortSignal,
  EXPO_PUSH_TIMEOUT_MS: 2000,
  RESPONSE_TOO_LARGE: "too large",
  combineSignals: (signal, timeout) => signal ?? timeout,
  readExpoPushBody: (response) => response.json(),
  getLogger: () => ({ error() {} }),
};
try {
  runInNewContext(
    stripTypeScriptTypes(
      dispatcher.replace("http://10.231.0.1:4750", `http://127.0.0.1:${proxy.address().port}`) +
        "\n" +
        post +
        "\nglobalThis.closeDispatcher = () => expoDispatcher.close();",
    ),
    context,
  );
  for (const path of ["/--/api/v2/push/send", "/--/api/v2/push/getReceipts"]) {
    const result = await context.postToExpo(`http://expo.test${path}`, { ids: ["ticket"] });
    assert.equal(result.status, 200, JSON.stringify(result));
    assert.equal(requests.at(-1).path, path);
    assert.equal(requests.at(-1).method, "POST");
    assert.deepEqual(requests.at(-1).body, { ids: ["ticket"] });
  }
  assert.equal(requests.length, 2);
} finally {
  await context.closeDispatcher?.();
  for (const socket of sockets) socket.destroy();
  await new Promise((resolve) => proxy.close(resolve));
  await new Promise((resolve) => origin.close(resolve));
}
