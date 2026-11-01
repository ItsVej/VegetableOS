// Loaded inside the API process, before upstream registers any HTTP handler.
// Block all RPC batching: it can otherwise hide procedure names in the body.
const http = require("node:http");
const emit = http.Server.prototype.emit;
http.Server.prototype.emit = function (event, ...args) {
  if (event === "request" || event === "upgrade") {
    const [req, res] = args;
    const refuse = (code) => {
      if (event === "upgrade") {
        res.end(
          `HTTP/1.1 ${code} ${code === 400 ? "Bad Request" : "Forbidden"}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`,
        );
      } else res.writeHead(code).end();
    };
    let path;
    try {
      path = decodeURIComponent(new URL(req.url, "http://localhost").pathname);
      if (/[%\\?#]/.test(path)) throw Error("ambiguous path");
      path = new URL("http://localhost" + path).pathname.replace(/\/+$/, "");
    } catch {
      refuse(400);
      return true;
    }
    if (
      Object.keys(req.headers || {}).some((key) => /batch/i.test(key)) ||
      event === "upgrade" ||
      path === "/rpc" ||
      path === "/api/rpc" ||
      /[?&]batch(?:=|&|$)/i.test(req.url) ||
      /integrations|connectors|agentSkills\/(create|update|remove)|skills\/(start|save|updateDraft|remove)|batch|,/i.test(
        path,
      )
    ) {
      refuse(403);
      return true;
    }
  }
  return emit.call(this, event, ...args);
};
