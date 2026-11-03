import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render as renderRaw, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { Chat, mergeHistory, statusMessage, Transcript } from "./-chat";
import { type Part, readEvents, updateParts, visibleText } from "./-stream";

function render(ui: React.ReactNode) {
  return renderRaw(<QueryClientProvider client={new QueryClient()}>{ui}</QueryClientProvider>);
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

test("HTML, markdown links, images and tool results remain inert text", () => {
  const payload =
    '<img src="https://evil.test/x" onerror="alert(1)"><script>alert(1)</script> [x](javascript:alert(1)) ![x](data:text/html,evil)';
  let parts = updateParts(
    [],
    {
      type: "message.part.updated",
      properties: {
        part: { id: "text", sessionID: "ses_1", type: "text", text: payload },
      },
    },
    "ses_1",
  );
  parts = updateParts(
    parts,
    {
      type: "message.part.updated",
      properties: {
        part: { id: "tool", sessionID: "ses_1", type: "tool", state: { output: payload } },
      },
    },
    "ses_1",
  );
  const { container } = render(<Transcript parts={parts} />);
  expect(container.textContent).toContain(payload);
  expect(container.querySelector("img, script, a, iframe, button")).toBeNull();
});

test("UTF-8 and CRLF SSE assembly, snapshots, deltas, and session isolation", async () => {
  const event = {
    type: "message.part.updated",
    properties: {
      part: {
        id: "p",
        sessionID: "ses_1",
        type: "text",
        text: "🌱",
      },
    },
  };
  const bytes = new TextEncoder().encode(
    `data: ${JSON.stringify(event)}\r\n\r\ndata: ${JSON.stringify({
      type: "message.part.delta",
      properties: { sessionID: "ses_1", partID: "p", field: "text", delta: " hello" },
    })}\n\n`,
  );
  const response = {
    ok: true,
    body: new ReadableStream({
      start(controller) {
        for (const byte of bytes) controller.enqueue(new Uint8Array([byte]));
        controller.close();
      },
    }),
  } as Response;
  let parts: Part[] = [];
  await readEvents(response, new AbortController().signal, (e) => {
    parts = updateParts(parts, e, "ses_1");
  });
  expect(parts).toEqual([
    expect.objectContaining({ id: "p", text: "🌱 hello", role: "assistant", type: "text" }),
  ]);
  expect(updateParts(parts, event, "ses_other")).toBe(parts);
});

test("aborting cancels the stream reader", async () => {
  const cancel = vi.fn();
  const controller = new AbortController();
  const response = { ok: true, body: new ReadableStream({ cancel }) } as Response;
  const reading = readEvents(response, controller.signal, vi.fn());
  controller.abort();
  await reading;
  expect(cancel).toHaveBeenCalledOnce();
});

test("chat aborts work and links to approvals without calling approval or WebAuthn APIs", async () => {
  const cancel = vi.fn();
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => {
    if (url.endsWith("/event")) return { ok: true, body: new ReadableStream({ cancel }) };
    if (url.endsWith("/message")) return { ok: true, json: async () => [] };
    if (url.endsWith("/abort")) return { ok: true };
    if (options?.method === "POST") return { ok: true, json: async () => ({ id: "ses_1" }) };
    return { ok: true, json: async () => [] };
  });
  vi.stubGlobal("fetch", fetcher);
  render(<Chat />);
  expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  fireEvent.change(screen.getByLabelText("Message"), { target: { value: "<script>bad</script>" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(fetcher).toHaveBeenCalledWith("/owner/assistant/session/ses_1/prompt_async", expect.anything()),
  );
  await waitFor(() => expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled());
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Stop" })).toBeNull());
  expect(cancel).not.toHaveBeenCalled();
  expect(screen.getByRole("link", { name: "Approvals" })).toHaveAttribute("href", "/approvals/");
  expect(fetcher.mock.calls.every(([url]) => url.startsWith("/owner/assistant/"))).toBe(true);
});

test("stable ordering, rendered types, labels, completion and visible controls", () => {
  const event = (id: string, type = "text", text = "hello") => ({
    type: "message.part.updated",
    properties: {
      part: {
        id,
        messageID: "msg_1",
        sessionID: "ses_1",
        type,
        text,
        tool: "shell",
        state: { status: "completed", output: "ok" },
      },
    },
  });
  let parts = updateParts([], event("a"), "ses_1", "owner");
  parts = updateParts(parts, event("b", "tool"), "ses_1");
  parts = updateParts(parts, event("a", "text", "changed"), "ses_1");
  expect(parts.map((p) => p.id)).toEqual(["a", "b"]);
  for (let i = 0; i < 300; i++) parts = updateParts(parts, event(`step${i}`, "reasoning"), "ses_1");
  expect(parts).toHaveLength(2);
  const { container } = render(<Transcript parts={parts} />);
  expect(screen.getByText("User message")).toBeVisible();
  expect(screen.getByText("Looked up information")).toBeVisible();
  expect(container.querySelector("details")).not.toHaveAttribute("open");
  expect(container.querySelector("pre")).toHaveAttribute("dir", "auto");
  expect(visibleText("x\u202ey\u2066z\u0000")).toBe("x[U+202E]y[U+2066]z[U+0000]");
  expect(container.querySelector("[aria-live]")?.textContent).toBe("");
});

test("malformed and oversized single events do not discard later valid events", async () => {
  const bytes = new TextEncoder().encode(
    `data: bad\n\ndata: ${"x".repeat(300 * 1024)}\n\ndata: {"type":"ok"}\n\n`,
  );
  const events: unknown[] = [];
  await readEvents(
    {
      ok: true,
      body: new ReadableStream({
        start(c) {
          for (let i = 0; i < bytes.length; i += 4096) c.enqueue(bytes.slice(i, i + 4096));
          c.close();
        },
      }),
    } as Response,
    new AbortController().signal,
    (e) => events.push(e),
  );
  expect(events).toEqual([{ type: "ok" }]);
});

test("request statuses have specific readable errors", () => {
  expect(new Set([400, 408, 413, 429].map(statusMessage)).size).toBe(4);
  expect(statusMessage(408)).toContain("timed out");
  expect(statusMessage(413)).toContain("too large");
  expect(statusMessage(429)).toContain("Too many");
});

test("reconnect reloads history and failed history never disables Send", async () => {
  let streams = 0;
  const fetcher = vi.fn(async (url: string, options?: RequestInit) => {
    if (url.endsWith("/event")) {
      streams++;
      return {
        ok: true,
        body: new ReadableStream({
          start(c) {
            if (streams === 1) c.close();
          },
        }),
      };
    }
    if (url.endsWith("/message")) throw new SyntaxError("raw history failure");
    if (options?.method === "POST") return { ok: true, json: async () => ({ id: "ses_1" }) };
    return { ok: true, json: async () => [] };
  });
  vi.stubGlobal("fetch", fetcher);
  render(<Chat />);
  fireEvent.click(screen.getByRole("button", { name: "New conversation" }));
  await screen.findByText(/History could not be loaded/);
  fireEvent.change(screen.getByLabelText("Message"), { target: { value: "hello" } });
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
  await waitFor(() => expect(streams).toBe(2), { timeout: 2500 });
  expect(fetcher.mock.calls.filter(([url]) => url.endsWith("/message"))).toHaveLength(2);
  expect(screen.queryByText(/SyntaxError/)).toBeNull();
});

const historyMessage = (id: string, text: string, complete = true, role = "assistant") => ({
  info: { id: `msg_${id}`, sessionID: "ses_1", role, time: complete ? { completed: 1 } : {} },
  parts: [{ id, messageID: `msg_${id}`, sessionID: "ses_1", type: "text", text }],
});

test("opening mid-run derives working from history and Stop can abort even without status events", async () => {
  const fetcher = vi.fn(async (url: string) => {
    if (url.endsWith("/event")) return { ok: true, body: new ReadableStream() };
    if (url.endsWith("/message"))
      return { ok: true, json: async () => [historyMessage("a", "Working", false)] };
    return { ok: true, json: async () => [{ id: "ses_1", title: "Existing" }] };
  });
  vi.stubGlobal("fetch", fetcher);
  render(<Chat />);
  await screen.findByRole("option", { name: "Existing" });
  fireEvent.change(screen.getByLabelText("Conversation"), { target: { value: "ses_1" } });
  await screen.findByText(/Assistant is working/);
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  await waitFor(() =>
    expect(fetcher).toHaveBeenCalledWith("/owner/assistant/session/ses_1/abort", expect.anything()),
  );
  await waitFor(() => expect(screen.queryByText(/Assistant is working/)).toBeNull());
  expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
});

test("erroring streams clear errors on connect and long rotations reset the backoff", async () => {
  let stream: ReadableStreamDefaultController<Uint8Array>;
  let streams = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url.endsWith("/event")) {
        streams++;
        return {
          ok: true,
          body: new ReadableStream<Uint8Array>({
            start(c) {
              stream = c;
            },
          }),
        };
      }
      if (url.endsWith("/message")) return { ok: true, json: async () => [] };
      return { ok: true, json: async () => [{ id: "ses_1", title: "Existing" }] };
    }),
  );
  const { container } = render(<Chat />);
  await screen.findByRole("option", { name: "Existing" });
  vi.useFakeTimers();
  await act(async () => {
    fireEvent.change(screen.getByLabelText("Conversation"), { target: { value: "ses_1" } });
  });
  for (let attempt = 0; attempt < 6; attempt++) {
    await act(async () => {
      stream.error(new TypeError("network"));
    });
    expect(screen.getByRole("alert")).toHaveTextContent("Chat request failed");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(Math.min(30000, 1000 * 2 ** attempt));
    });
    expect(streams).toBe(attempt + 2);
    expect(screen.queryByRole("alert")).toBeNull();
  }
  for (let rotation = 0; rotation < 2; rotation++) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(240000);
      stream.error(new TypeError("rotation"));
    });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(container.querySelector('[role="status"]')).toBeNull();
    const before = streams;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(999);
    });
    expect(streams).toBe(before);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(streams).toBe(before + 1);
  }
});

test("reconnect rebuilds history in snapshot order, fills the gap, and announces only live text completion", async () => {
  let stream: ReadableStreamDefaultController<Uint8Array>;
  let loads = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url.endsWith("/event"))
        return {
          ok: true,
          body: new ReadableStream<Uint8Array>({
            start(c) {
              stream = c;
            },
          }),
        };
      if (url.endsWith("/message"))
        return {
          ok: true,
          json: async () =>
            ++loads === 1
              ? [historyMessage("a", "Older"), historyMessage("b", "Partial", false)]
              : [
                  historyMessage("a", "Older"),
                  historyMessage("b", "Partial filled in"),
                  historyMessage("c", "Missed"),
                ],
        };
      return { ok: true, json: async () => [{ id: "ses_1", title: "Existing" }] };
    }),
  );
  const { container } = render(<Chat />);
  await screen.findByRole("option", { name: "Existing" });
  fireEvent.change(screen.getByLabelText("Conversation"), { target: { value: "ses_1" } });
  await screen.findByText("Partial");
  const announcements = container.querySelector("[aria-live]");
  expect(announcements?.textContent).toBe("");
  vi.useFakeTimers();
  await act(async () => {
    stream.close();
  });
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1000);
  });
  expect(Array.from(container.querySelectorAll("article pre"), (p) => p.textContent)).toEqual([
    "Older",
    "Partial filled in",
    "Missed",
  ]);
  expect(announcements?.textContent).toBe("");
  const emit = (event: unknown) =>
    stream.enqueue(new TextEncoder().encode(`data: ${JSON.stringify(event)}\n\n`));
  await act(async () => {
    emit({
      type: "message.part.updated",
      properties: { part: historyMessage("d", "Live text", false).parts[0] },
    });
  });
  expect(announcements?.textContent).toBe("");
  await act(async () => {
    emit({ type: "message.updated", properties: { info: historyMessage("d", "Live text").info } });
    emit({
      type: "message.part.updated",
      properties: {
        part: {
          id: "tool",
          sessionID: "ses_1",
          type: "tool",
          state: { status: "completed", output: "secret tool JSON" },
        },
      },
    });
  });
  expect(announcements?.textContent).toBe("Assistant: Live text");
});

test("history merge retains longer live text and live-only tail, and trims the oldest end", () => {
  const part = (id: string, text: string): Part => ({
    id,
    text,
    type: "text",
    role: "assistant",
    complete: false,
  });
  const rows = Array.from({ length: 201 }, (_, i) => part(String(i), "snapshot"));
  const result = mergeHistory(rows, [part("199", "longer live text"), part("tail", "new live")]);
  expect(result).toHaveLength(200);
  expect(result[0]?.id).toBe("2");
  expect(result.slice(-3).map((p) => p.text)).toEqual(["longer live text", "snapshot", "new live"]);
});

test("history window keeps older current parts before the snapshot and live-only parts at the tail", () => {
  const part = (id: string): Part => ({ id, text: id, type: "text", role: "assistant", complete: true });
  const rows = [part("b"), part("c")];
  expect(mergeHistory(rows, [part("a"), part("b")]).map((p) => p.id)).toEqual(["a", "b", "c"]);
  expect(mergeHistory(rows, [part("a"), part("b"), part("c"), part("d")]).map((p) => p.id)).toEqual([
    "a",
    "b",
    "c",
    "d",
  ]);
  expect(mergeHistory(rows, [part("d")]).map((p) => p.id)).toEqual(["b", "c", "d"]);
  const older = Array.from({ length: 200 }, (_, i) => part(`old${i}`));
  const trimmed = mergeHistory(rows, [...older, part("b"), part("d")]);
  expect(trimmed).toHaveLength(200);
  expect(trimmed[0]?.id).toBe("old3");
  expect(trimmed.slice(-3).map((p) => p.id)).toEqual(["b", "c", "d"]);
});

test("after a long disconnect, parts from before it stay above a non-overlapping snapshot", () => {
  const part = (id: string): Part => ({ id, text: id, type: "text", role: "assistant", complete: true });
  const rows = [part("b"), part("c")];
  expect(mergeHistory(rows, [part("a")], new Set()).map((p) => p.id)).toEqual(["a", "b", "c"]);
  expect(mergeHistory(rows, [part("a"), part("d")], new Set(["d"])).map((p) => p.id)).toEqual([
    "a",
    "b",
    "c",
    "d",
  ]);
});

test.each(["idle", "busy"])("live %s status takes precedence over late history", async (status) => {
  let stream: ReadableStreamDefaultController<Uint8Array>;
  let resolveHistory!: (messages: ReturnType<typeof historyMessage>[]) => void;
  const history = new Promise<ReturnType<typeof historyMessage>[]>((resolve) => {
    resolveHistory = resolve;
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url.endsWith("/event"))
        return {
          ok: true,
          body: new ReadableStream<Uint8Array>({
            start: (c) => {
              stream = c;
            },
          }),
        };
      if (url.endsWith("/message")) return { ok: true, json: () => history };
      return { ok: true, json: async () => [{ id: "ses_1", title: "Existing" }] };
    }),
  );
  render(<Chat />);
  await screen.findByRole("option", { name: "Existing" });
  await act(async () => {
    fireEvent.change(screen.getByLabelText("Conversation"), { target: { value: "ses_1" } });
  });
  await act(async () => {
    stream.enqueue(
      new TextEncoder().encode(
        `data: ${JSON.stringify({
          type: "session.status",
          properties: { sessionID: "ses_1", status: { type: status } },
        })}\n\n`,
      ),
    );
  });
  await act(async () => {
    resolveHistory([historyMessage("a", "Late history", status === "busy")]);
  });
  expect(screen.getByText("Late history")).toBeVisible();
  expect(!!screen.queryByText(/Assistant is working/)).toBe(status === "busy");
});

test("Send rate-limit errors survive a successful reconnect", async () => {
  let stream: ReadableStreamDefaultController<Uint8Array>;
  let streams = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (url.endsWith("/event")) {
        streams++;
        return {
          ok: true,
          body: new ReadableStream<Uint8Array>({
            start: (c) => {
              stream = c;
            },
          }),
        };
      }
      if (url.endsWith("/message")) return { ok: true, json: async () => [] };
      if (url.endsWith("/prompt_async")) return { ok: false, status: 429 };
      return { ok: true, json: async () => [{ id: "ses_1", title: "Existing" }] };
    }),
  );
  render(<Chat />);
  await screen.findByRole("option", { name: "Existing" });
  vi.useFakeTimers();
  await act(async () => {
    fireEvent.change(screen.getByLabelText("Conversation"), { target: { value: "ses_1" } });
  });
  fireEvent.change(screen.getByLabelText("Message"), { target: { value: "hello" } });
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
  });
  expect(screen.getByRole("alert")).toHaveTextContent(statusMessage(429));
  await act(async () => {
    stream.error(new TypeError("network"));
  });
  expect(screen.getAllByRole("alert")).toHaveLength(2);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1000);
  });
  expect(streams).toBe(2);
  expect(screen.getByRole("alert")).toHaveTextContent(statusMessage(429));
});

test.each([503, 502])(
  "explains operator setup on relay refusal %s instead of showing broken chat",
  async (status) => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response("", { status })),
    );
    render(<Chat />);
    expect(await screen.findByRole("heading", { name: "Set up the Assistant" })).toBeVisible();
    expect(screen.getByText("Assistant setup status unavailable. Check again.")).toBeVisible();
    expect(screen.getByRole("link", { name: "Approvals" })).toHaveAttribute("href", "/approvals");
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
  },
);

test.each(["/prompt_async", "/session"])("503 from %s keeps the loaded transcript", async (failedPath) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, options?: RequestInit) => {
      if (options?.method === "POST" && url.endsWith(failedPath)) return { ok: false, status: 503 };
      if (url.endsWith("/event")) return { ok: true, body: new ReadableStream() };
      if (url.endsWith("/message"))
        return { ok: true, json: async () => [historyMessage("saved", "Saved transcript")] };
      return { ok: true, json: async () => [{ id: "ses_1", title: "Existing" }] };
    }),
  );
  render(<Chat />);
  await screen.findByRole("option", { name: "Existing" });
  fireEvent.change(screen.getByLabelText("Conversation"), { target: { value: "ses_1" } });
  await screen.findByText("Saved transcript");
  fireEvent.change(screen.getByLabelText("Message"), { target: { value: "hello" } });
  fireEvent.click(
    screen.getByRole("button", { name: failedPath === "/session" ? "New conversation" : "Send" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(statusMessage(503));
  expect(screen.getByText("Saved transcript")).toBeVisible();
  expect(screen.queryByText("Set up the Assistant")).toBeNull();
});
