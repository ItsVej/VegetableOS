import { execFileSync } from "node:child_process";
import { test } from "node:test";

test("Rakazo domain validation and public phone landing page", () => {
  execFileSync("python3", ["recipes/rakazo/test_configure.py"], { stdio: "pipe" });
});

test("Rakazo pinned runtime and publication checks", () => {
  execFileSync("python3", ["recipes/rakazo/test_runtime.py"], { stdio: "pipe" });
});

test("Rakazo web normalises denied paths and overwrites forwarded identities", async () => {
  const { readFileSync } = await import("node:fs");
  const { runInNewContext } = await import("node:vm");
  const assert = await import("node:assert/strict");
  let handler;
  let proxied;
  const http = {
    createServer(fn) {
      handler = fn;
      return { listen() {} };
    },
    request(options) {
      proxied = options;
      return { on() {} };
    },
  };
  runInNewContext(readFileSync("recipes/rakazo/start.cjs", "utf8"), {
    process: { argv: ["node", "start", "web"] },
    URL,
    require(name) {
      if (name === "node:fs") return { readFileSync: () => '{"origin":"https://bot.example.net"}' };
      if (name === "node:http") return http;
      if (name === "node:child_process") return {};
      if (name === "node:path") return {};
      throw Error(name);
    },
  });
  for (const url of ["/api/%69ntegrations", "/api/x/../integrations", "/rpc/agentSkills%2fcreate"]) {
    let status;
    handler(
      { url, headers: {}, method: "GET" },
      {
        writeHead(code) {
          status = code;
          return { end() {} };
        },
      },
    );
    assert.equal(status, 403);
  }
  handler(
    {
      url: "/api/auth/session?callback=a%26b",
      method: "GET",
      headers: { "x-forwarded-for": "spoof", forwarded: "spoof" },
      socket: { remoteAddress: "192.0.2.5" },
      pipe() {},
    },
    {},
  );
  assert.equal(proxied.headers["x-forwarded-for"], "192.0.2.5");
  assert.equal(proxied.headers.forwarded, undefined);
  assert.equal(proxied.headers.host, "bot.example.net");
  assert.equal(proxied.path, "/api/auth/session?callback=a%26b");
  handler(
    {
      url: "/api/threads/encoded%2Fid?callback=a%26b",
      method: "GET",
      headers: { "x-forwarded-for": "spoof", "cf-connecting-ip": "198.51.100.7" },
      socket: { remoteAddress: "192.0.2.5" },
      pipe() {},
    },
    {},
  );
  assert.equal(proxied.headers["x-forwarded-for"], "198.51.100.7");
  assert.equal(proxied.path, "/api/threads/encoded%2Fid?callback=a%26b");
});
