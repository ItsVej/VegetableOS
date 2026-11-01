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

test("Rakazo API process refuses draft, integration and batch routes before handlers", async () => {
  const { readFileSync } = await import("node:fs");
  const { runInNewContext } = await import("node:vm");
  const assert = await import("node:assert/strict");
  let reached = 0;
  class Server {
    emit() {
      reached++;
      return true;
    }
  }
  runInNewContext(readFileSync("recipes/rakazo/api-guard.cjs", "utf8"), {
    URL,
    require() {
      return { Server };
    },
  });
  for (const url of [
    "/rpc/skills/save",
    "/rpc/skills/updateDraft",
    "/rpc/skills/remove",
    "/api/integrations",
    "/rpc/batch",
    "/rpc/one,two",
    "/rpc/%69ntegrations",
  ]) {
    let code;
    new Server().emit(
      "request",
      { url },
      {
        writeHead(c) {
          code = c;
          return { end() {} };
        },
      },
    );
    assert.equal(code, 403, url);
  }
  for (const event of ["request", "upgrade"]) {
    for (const req of [
      { url: "/rpc/" },
      { url: "/api/rpc///" },
      { url: "/rpc/skills/save" },
      { url: "/rpc/safe", headers: { "x-orpc-batch": "1" } },
    ]) {
      let rejected = false;
      new Server().emit(event, req, {
        writeHead(code) {
          assert.equal(code, 403);
          rejected = true;
          return { end() {} };
        },
        end(response) {
          assert.match(response, /^HTTP\/1.1 403/);
          rejected = true;
        },
      });
      assert.equal(rejected, true);
    }
  }
  assert.equal(reached, 0);
  new Server().emit("request", { url: "/api/auth/session" }, {});
  assert.equal(reached, 1);
});
