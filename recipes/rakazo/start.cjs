// Task capability arrives as a private file, never Docker/Incus environment config.
const fs = require("node:fs");
const { spawn } = require("node:child_process");
const config = JSON.parse(
  fs.readFileSync(process.argv[2] === "web" ? "/run/rakazo/origin.json" : "/run/rakazo/runtime.json", "utf8"),
);
if (process.argv[2] === "web") {
  const http = require("node:http");
  const path = require("node:path");
  const types = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript",
    ".css": "text/css",
    ".svg": "image/svg+xml",
  };
  http
    .createServer((req, res) => {
      let url;
      try {
        url = new URL(req.url, "http://localhost");
        const decoded = decodeURIComponent(url.pathname);
        if (/[%\\?#]/.test(decoded)) throw Error("ambiguous path");
        url.pathname = new URL("http://localhost" + decoded).pathname;
      } catch {
        res.writeHead(400).end();
        return;
      }
      if (url.pathname.startsWith("/api/") || url.pathname.startsWith("/rpc/")) {
        // No third-party integration/skill mutation surface on the public origin.
        if (
          /integrations|connectors|agentSkills\/(create|update|remove)|skills\/(start|save|updateDraft|remove)/i.test(
            url.pathname,
          )
        ) {
          res.writeHead(403).end();
          return;
        }
        const headers = { ...req.headers, host: new URL(config.origin).host };
        // Cloudflare overwrites this header; direct requests use the socket peer.
        headers["x-forwarded-for"] = req.headers["cf-connecting-ip"] || req.socket.remoteAddress;
        delete headers.forwarded;
        const upstream = http.request(
          {
            hostname: "api",
            port: 3100,
            // Classify the normalised path above, preserve upstream route parameters.
            path: req.url,
            method: req.method,
            headers,
          },
          (reply) => {
            res.writeHead(reply.statusCode, reply.headers);
            reply.pipe(res);
          },
        );
        upstream.on("error", () => res.writeHead(502).end());
        req.pipe(upstream);
        return;
      }
      let file =
        url.pathname === "/connect-phone"
          ? "/data/public/phone.html"
          : url.pathname === "/connect-phone.js"
            ? "/data/public/connect-phone.js"
            : path.join("/app/apps/web/dist", url.pathname);
      if (!file.startsWith("/data/public/") && !file.startsWith("/app/apps/web/dist/")) {
        res.writeHead(404).end();
        return;
      }
      if (!fs.existsSync(file) || !fs.statSync(file).isFile()) file = "/app/apps/web/dist/index.html";
      res.setHeader("Content-Type", types[path.extname(file)] || "application/octet-stream");
      res.setHeader("X-Content-Type-Options", "nosniff");
      if (file.startsWith("/data/public/"))
        res.setHeader(
          "Content-Security-Policy",
          "default-src 'none'; script-src 'self'; base-uri 'none'; frame-ancestors 'none'",
        );
      fs.createReadStream(file).pipe(res);
    })
    .listen(8080, "0.0.0.0");
} else {
  const token = fs.readFileSync("/run/rakazo/task-token", "utf8").trim();
  if (!/^[A-Za-z0-9._~-]{16,4096}$/.test(token)) throw Error("invalid task capability");
  if (process.env.SIGNUPS_ENABLED !== "false" || process.env.MCP_STDIO_ENABLED !== "false")
    throw Error("unsafe runtime");
  const env = {
    ...process.env,
    DATABASE_URL: config.database_url,
    BETTER_AUTH_SECRET: config.auth_secret,
    BETTER_AUTH_URL: config.origin,
    WEB_ORIGIN: config.origin,
    API_URL: config.origin,
    VEG_BROKER_TASK_TOKEN: token,
  };
  const child = spawn(process.execPath, ["--require", "/run/rakazo/api-guard.cjs", process.argv[2]], {
    env,
    stdio: "inherit",
  });
  for (const signal of ["SIGTERM", "SIGINT"]) process.on(signal, () => child.kill(signal));
  child.on("exit", (code) => process.exit(code ?? 1));
}
