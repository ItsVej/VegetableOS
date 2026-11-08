#!/usr/bin/env node
// Opt-in real MSP probe. SDK 1.4.6 matches T3 0.1.6; no vendor account is used.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { chmod, mkdir, mkdtemp, open, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const options = Object.fromEntries(
  Array.from({ length: (process.argv.length - 2) / 2 }, (_, i) => [
    process.argv[i * 2 + 2],
    process.argv[i * 2 + 3],
  ]),
);
assert(
  options["--binary"] && options["--sdk"],
  "--binary <verified Muse> --sdk <SDK 1.4.6 package directory> required",
);
const binary = resolve(options["--binary"]),
  sdkPath = resolve(options["--sdk"]);
assert.equal(JSON.parse(await readFile(join(sdkPath, "package.json"), "utf8")).version, "1.4.6");
const hash = createHash("sha256");
for await (const chunk of createReadStream(binary)) hash.update(chunk);
assert.equal(hash.digest("hex"), "0809aac7cb58d18f5022b6d05e02aa1974683c0ec430e5f04d25b60ed17de2da");
const { spawnMspConnection, MuseClient, readSessionDurability } = await import(
  pathToFileURL(join(sdkPath, "dist/src/index.js")).href
);
const root = await mkdtemp(join(process.env.TMPDIR ?? tmpdir(), "veg-muse-probe-"));
const home = join(root, "home");
await mkdir(home);
const fixture = join(home, "fixture.txt");
await writeFile(fixture, "FIXTURE_FILE_RESULT\n");
await mkdir(join(home, ".veg-muse/config/muse"), { recursive: true, mode: 0o700 });
await writeFile(join(home, ".veg-muse/config/muse/AGENTS.md"), "VOB_MUSE_INSTRUCTIONS_SENTINEL_119\n");
const calls = [],
  mcpMethods = [];
let readIssued = false,
  mcpIssued = false,
  holdTurn = false;
let waitingResolve, finishResolve;
const waiting = new Promise((r) => {
  waitingResolve = r;
});
const finish = new Promise((r) => {
  finishResolve = r;
});
const findTool = (body, name) => {
  for (const tool of body.tools ?? []) {
    if (tool.type === "namespace") {
      const member = tool.tools.find((f) => f.name.includes(name));
      if (member) return { name: `${tool.name}.${member.name}` };
    } else if (tool.name?.includes(name)) return { name: tool.name };
  }
  return undefined;
};
const server = createServer(async (req, res) => {
  try {
    if (req.url === "/mcp" && req.method === "GET") {
      res.writeHead(405);
      res.end();
      return;
    }
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const raw = Buffer.concat(chunks);
    assert(raw.length < 2_000_000);
    if (req.url === "/mcp") {
      assert.equal(req.headers.authorization, "Bearer fixture-mcp-session");
      const value = JSON.parse(raw);
      mcpMethods.push(value.method);
      if (value.id === undefined) {
        res.writeHead(202);
        res.end();
        return;
      }
      const result =
        value.method === "initialize"
          ? {
              protocolVersion: value.params.protocolVersion,
              capabilities: { tools: {} },
              serverInfo: { name: "fixture", version: "1" },
            }
          : value.method === "tools/list"
            ? {
                tools: [
                  {
                    name: "fixture_value",
                    description: "Return fixture value",
                    inputSchema: { type: "object", properties: {} },
                    annotations: { readOnlyHint: true },
                  },
                ],
              }
            : { content: [{ type: "text", text: "FIXTURE_MCP_RESULT" }] };
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ jsonrpc: "2.0", id: value.id, result }));
      return;
    }
    assert.equal(req.headers.authorization, "Bearer fixture-workspace-capability");
    if (req.method === "GET") {
      assert.equal(req.url, "/muse-code/models");
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(
        JSON.stringify({
          object: "list",
          data: [
            {
              id: "muse-wonder-1.0",
              object: "model",
              metadata: {
                "muse-code": {
                  release_date: "2026-10-12",
                  is_hidden: false,
                  limit: { context: 1007997, output: 128000 },
                },
              },
            },
          ],
        }),
      );
      return;
    }
    assert.equal(req.url, "/v1/responses");
    const body = JSON.parse(raw);
    calls.push(body);
    assert.equal(body.model, "muse-wonder-1.0");
    assert.equal(body.store, false);
    const driving = Boolean(findTool(body, "read_file") && findTool(body, "fixture_value"));
    if (holdTurn && driving) {
      waitingResolve();
      await finish;
    }
    let item;
    if (findTool(body, "submit_reminder_decision")) {
      item = {
        type: "function_call",
        id: `fc_reminder_${calls.length}`,
        call_id: `call_reminder_${calls.length}`,
        ...findTool(body, "submit_reminder_decision"),
        arguments: JSON.stringify({
          decision: "none",
          reason: "Synthetic fixture",
          advisory_text: null,
          confidence: "high",
          priority: null,
          skill_id: null,
          visible_for_steps: null,
        }),
        status: "completed",
      };
    } else if (driving && !JSON.stringify(body.input).includes("FIXTURE_FILE_RESULT")) {
      readIssued = true;
      item = {
        type: "function_call",
        id: `fc_read_${calls.length}`,
        call_id: `call_read_${calls.length}`,
        ...findTool(body, "read_file"),
        arguments: JSON.stringify({ path: fixture }),
        status: "completed",
      };
    } else if (driving && !JSON.stringify(body.input).includes("FIXTURE_MCP_RESULT")) {
      assert(JSON.stringify(body.input).includes("FIXTURE_FILE_RESULT"), "Native read result missing");
      mcpIssued = true;
      item = {
        type: "function_call",
        id: `fc_mcp_${calls.length}`,
        call_id: `call_mcp_${calls.length}`,
        ...findTool(body, "fixture_value"),
        arguments: "{}",
        status: "completed",
      };
    } else {
      item = {
        type: "message",
        id: "msg_fixture",
        role: "assistant",
        channel: "final",
        status: "completed",
        content: [{ type: "output_text", text: "fixture Muse hello", annotations: [] }],
      };
    }
    const response = {
      id: `resp_${calls.length}`,
      object: "response",
      created_at: 0,
      model: "muse-wonder-1.0",
      status: "completed",
      output: [item],
      usage: {
        input_tokens: 5,
        output_tokens: 4,
        total_tokens: 9,
        input_tokens_details: { cached_tokens: 0 },
        output_tokens_details: { reasoning_tokens: 0 },
      },
    };
    const events = [
      { type: "response.created", response: { ...response, status: "in_progress", output: [] } },
      {
        type: "response.output_item.added",
        output_index: 0,
        item: {
          ...item,
          status: "in_progress",
          ...(item.type === "function_call" ? { arguments: "" } : { content: [] }),
        },
      },
    ];
    if (item.type === "function_call")
      events.push(
        {
          type: "response.function_call_arguments.delta",
          output_index: 0,
          item_id: item.id,
          delta: item.arguments,
        },
        {
          type: "response.function_call_arguments.done",
          output_index: 0,
          item_id: item.id,
          arguments: item.arguments,
        },
      );
    else
      events.push(
        {
          type: "response.output_text.delta",
          output_index: 0,
          content_index: 0,
          item_id: item.id,
          delta: "fixture Muse hello",
        },
        {
          type: "response.output_text.done",
          output_index: 0,
          content_index: 0,
          item_id: item.id,
          text: "fixture Muse hello",
        },
      );
    events.push(
      { type: "response.output_item.done", output_index: 0, item },
      { type: "response.completed", response },
    );
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    res.end(
      events
        .map(
          (event, i) => `event: ${event.type}\ndata: ${JSON.stringify({ ...event, sequence_number: i })}\n\n`,
        )
        .join(""),
    );
  } catch (error) {
    res.writeHead(500);
    res.end("synthetic fixture refused");
    console.error(error.message);
  }
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const endpoint = `http://127.0.0.1:${server.address().port}`;
const launcher = fileURLToPath(new URL("muse-launch.py", import.meta.url));
const wrapper = join(root, "launcher.py");
await writeFile(
  wrapper,
  `#!/usr/bin/python3\nimport importlib.util,sys\ns=importlib.util.spec_from_file_location('launcher',${JSON.stringify(launcher)});m=importlib.util.module_from_spec(s);s.loader.exec_module(m)\nm.BINARY=${JSON.stringify(binary)}\nm.BROKER=${JSON.stringify(endpoint)}\nm.capability=lambda:'fixture-workspace-capability'\nsys.exit(m.main())\n`,
);
await chmod(wrapper, 0o700);
const config = {
  mcpServers: {
    fixture: {
      transport: "streamableHttp",
      mode: "optional",
      url: `${endpoint}/mcp`,
      headers: { Authorization: "Bearer fixture-mcp-session" },
    },
  },
};
let handshake;
const start = async (sessionId) => {
  handshake = spawnMspConnection({
    command: wrapper,
    args: ["serve", "--trust-workspace", "--disable-sandbox"],
    cwd: home,
    env: { HOME: home, PATH: "/usr/bin:/bin", TMPDIR: root, META_API_KEY: "vendor-fixture-never-real" },
    shutdownTimeoutMs: 1000,
  });
  const host = await handshake.initialize({
    clientInfo: { name: "t3_code", title: "T3 Code", version: "1" },
    capabilities: { requestedCapabilities: ["sessionMcp"] },
  });
  assert.equal(host.initializeResult.schema.version, 1);
  assert(host.initializeResult.grantedCapabilities.includes("sessionMcp"));
  const models = await host.connection.request("model/list", {});
  assert.deepEqual(
    models.models.map((m) => m.modelId),
    ["muse-wonder-1.0"],
  );
  const result = await host.connection.command(
    sessionId ? "session/resume" : "session/start",
    sessionId
      ? { sessionId, excludeItems: true, config, permissionProfile: ":unrestricted" }
      : {
          workspaceRoot: home,
          modelId: "muse-wonder-1.0",
          providerId: "meta",
          approvalMode: "allowAll",
          permissionProfile: ":unrestricted",
          config,
        },
  );
  const client = new MuseClient(host.connection, {
    host,
    durability: readSessionDurability(host.initializeResult),
  });
  const session = await client.resumeSession({ sessionId: result.session.sessionId });
  return { host, client, session };
};
const deadline = setTimeout(() => {
  console.error("native MSP probe deadline");
  finishResolve();
  void handshake?.close();
}, 45000);
try {
  let state = await start();
  const turn = await state.session.sendUserTurn({
    input: [{ type: "text", text: "Read the fixture file and MCP fixture, then reply hello." }],
  });
  const items = [];
  for await (const item of turn.items()) items.push(item);
  assert.equal((await turn.completed).params?.terminal, "completed");
  assert(JSON.stringify(items).includes("fixture Muse hello"));
  assert(readIssued && mcpIssued && mcpMethods.includes("tools/call"));
  assert(calls.some((body) => JSON.stringify(body.input).includes("FIXTURE_MCP_RESULT")));
  holdTurn = true;
  const cancelled = await state.session.sendUserTurn({
    input: [{ type: "text", text: "Wait for the synthetic endpoint." }],
  });
  await waiting;
  await state.host.connection.command("turn/cancel", {
    sessionId: state.session.sessionId,
    turnId: cancelled.turnId,
  });
  const cancelledOutcome = await cancelled.completed;
  assert.equal(cancelledOutcome.params?.terminal, "cancelled");
  finishResolve();
  holdTurn = false;
  const sessionId = state.session.sessionId;
  await handshake.close();
  state = await start(sessionId);
  const resumed = await state.session.sendUserTurn({
    input: [{ type: "text", text: "Continue after resume." }],
  });
  assert.equal((await resumed.completed).params?.terminal, "completed");
  assert(
    calls.some(
      (body) =>
        JSON.stringify(body.input).includes("FIXTURE_FILE_RESULT") &&
        JSON.stringify(body.input).includes("FIXTURE_MCP_RESULT"),
    ),
  );

  assert.ok(
    calls
      .filter((body) => findTool(body, "read_file") && findTool(body, "fixture_value"))
      .every((body) => JSON.stringify(body).includes("VOB_MUSE_INSTRUCTIONS_SENTINEL_119")),
    "Native Muse global instructions missing",
  );
  console.log("MUSE-NATIVE-MSP-CATALOG-FILE-MCP-CANCEL-RESUME PASS");
} finally {
  try {
    if (options["--requests"]) {
      const output = await open(options["--requests"], "wx", 0o600);
      try {
        await output.writeFile(JSON.stringify(calls));
      } finally {
        await output.close();
      }
    }
  } finally {
    clearTimeout(deadline);
    finishResolve();
    await handshake?.close();
    server.closeAllConnections();
    await new Promise((r) => server.close(r));
    await rm(root, { recursive: true, force: true });
  }
}
