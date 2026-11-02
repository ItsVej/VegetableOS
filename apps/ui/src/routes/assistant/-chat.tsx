import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { type Part, readEvents, updateParts, visibleText } from "./-stream";

const base = "/owner/assistant";
export async function chatRequest(path: string, body?: unknown, signal?: AbortSignal) {
  const response = await fetch(base + path, {
    method: body === undefined ? "GET" : "POST",
    credentials: "same-origin",
    cache: "no-store",
    ...(signal ? { signal } : {}),
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    body: body === undefined ? null : JSON.stringify(body),
  });
  if (!response.ok) throw new Error(statusMessage(response.status));
  return response;
}
export function statusMessage(status: number) {
  return (
    (
      {
        400: "Invalid chat request. Shorten or revise the message.",
        408: "Chat request timed out. Try again.",
        413: "Chat data is too large. Shorten the message or start a new session.",
        429: "Too many chat requests. Close unused chat tabs and try again.",
        401: "Sign in again to use chat.",
        403: "Sign in again to use chat.",
      } as Record<number, string>
    )[status] ?? "Chat unavailable. Check operator status and try again."
  );
}
function errorMessage(error: unknown) {
  return error instanceof Error && error.name === "Error"
    ? error.message
    : "Chat request failed. Please try again.";
}
// `live` holds the ids that arrived on the current stream. When nothing on screen overlaps the
// snapshot (a long disconnect moved the history window past it), older parts stay above the
// snapshot and only this stream's parts go below it.
export function mergeHistory(rows: Part[], current: Part[], live?: ReadonlySet<string>): Part[] {
  const snapshotIds = new Set(rows.map((part) => part.id));
  const firstMatch = current.findIndex((part) => snapshotIds.has(part.id));
  const lastMatch = current.findLastIndex((part) => snapshotIds.has(part.id));
  if (firstMatch === -1 && live) {
    return [
      ...current.filter((part) => !live.has(part.id)),
      ...rows,
      ...current.filter((part) => live.has(part.id)),
    ].slice(-200);
  }
  return [
    ...current.slice(0, Math.max(0, firstMatch)),
    ...rows.map((snapshot) => {
      const live = current.find((part) => part.id === snapshot.id);
      if (!live) return snapshot;
      const useSnapshot = snapshot.text.length >= live.text.length || (snapshot.complete && !live.complete);
      return {
        ...(useSnapshot ? snapshot : live),
        role: snapshot.role,
        complete: snapshot.complete || live.complete,
        announce: live.announce,
      };
    }),
    ...current.slice(lastMatch + 1).filter((part) => !snapshotIds.has(part.id)),
  ].slice(-200);
}
export function Transcript({ parts }: { parts: Part[] }) {
  return (
    <section aria-label="Assistant messages" className="space-y-3">
      {parts.map((part) => {
        const label =
          part.role === "owner"
            ? "User message"
            : part.role === "tool"
              ? `Tool: ${visibleText(part.tool ?? "Tool")}`
              : "Assistant";
        const content = (
          <pre
            dir="auto"
            style={{ unicodeBidi: "isolate" }}
            className="whitespace-pre-wrap break-words text-sm"
          >
            {visibleText(part.text)}
          </pre>
        );
        return (
          <article
            key={part.id}
            className={`rounded-lg border p-4 ${part.role === "owner" ? "bg-primary/10" : part.role === "tool" ? "bg-muted" : "bg-card"}`}
          >
            {part.type === "tool" ? (
              <details>
                <summary className="cursor-pointer font-medium" dir="auto" style={{ unicodeBidi: "isolate" }}>
                  {label}
                </summary>
                {content}
              </details>
            ) : (
              <>
                <p className="mb-2 font-medium">{label}</p>
                {content}
              </>
            )}
          </article>
        );
      })}
      <div className="sr-only" aria-live="polite" aria-atomic="false">
        {parts
          .filter((part) => part.announce && part.complete && part.type === "text")
          .map((part) => (
            <p key={part.id}>
              {part.role === "owner" ? "User message" : "Assistant"}: {visibleText(part.text)}
            </p>
          ))}
      </div>
    </section>
  );
}
export function Chat() {
  const [session, setSession] = useState("");
  const [sessions, setSessions] = useState<{ id: string; title: string }[]>([]);
  const [parts, setParts] = useState<Part[]>([]);
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState("");
  const [connectionError, setConnectionError] = useState("");
  const [busy, setBusy] = useState(false);
  const [connected, setConnected] = useState(false);
  const [working, setWorking] = useState(false);
  useEffect(() => {
    let active = true;
    chatRequest("/session")
      .then((r) => r.json())
      .then((rows) => {
        if (active && Array.isArray(rows))
          setSessions(
            rows
              .filter((r) => r && typeof r.id === "string" && /^ses_[A-Za-z0-9_]+$/.test(r.id))
              .map((r) => ({ id: r.id, title: typeof r.title === "string" ? r.title : r.id })),
          );
      })
      .catch((e) => {
        if (active) setError(errorMessage(e));
      });
    return () => {
      active = false;
    };
  }, []);
  useEffect(() => {
    if (!session) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let attempt = 0;
    let receivedStatus = false;
    const roles = new Map<string, Part["role"]>();
    setParts([]);
    setConnected(false);
    setWorking(false);
    setError("");
    setConnectionError("");
    let live = new Set<string>();
    async function history() {
      const streamIds = live;
      try {
        const messages = await (
          await chatRequest(`/session/${session}/message`, undefined, controller.signal)
        ).json();
        if (!controller.signal.aborted && Array.isArray(messages)) {
          let rows: Part[] = [];
          for (const message of messages) {
            const role = message.info?.role === "user" ? "owner" : "assistant";
            if (typeof message.info?.id === "string") roles.set(message.info.id, role);
            for (const part of Array.isArray(message.parts) ? message.parts : []) {
              rows = updateParts(rows, { type: "message.part.updated", properties: { part } }, session, role);
            }
            rows = updateParts(
              rows,
              { type: "message.updated", properties: { info: message.info } },
              session,
            );
          }
          const lastAssistant = messages.findLast((message) => message.info?.role === "assistant");
          if (!receivedStatus) setWorking(!!lastAssistant && !lastAssistant.info?.time?.completed);
          setParts((current) => mergeHistory(rows, current, streamIds));
        }
      } catch {
        if (!controller.signal.aborted)
          setError("History could not be loaded. You can still send messages or start a new session.");
      }
    }
    async function connect() {
      let opened: number | undefined;
      try {
        const response = await fetch(`${base}/event`, {
          credentials: "same-origin",
          cache: "no-store",
          signal: controller.signal,
        });
        if (!response.ok) throw new Error(statusMessage(response.status));
        if (controller.signal.aborted) {
          await response.body?.cancel();
          return;
        }
        setConnected(true);
        setConnectionError("");
        receivedStatus = false;
        live = new Set();
        opened = Date.now();
        void history();
        await readEvents(response, controller.signal, (event) => {
          const e = event as {
            type?: string;
            properties?: {
              info?: { id?: string; sessionID?: string; role?: string };
              part?: { id?: string; messageID?: string };
              sessionID?: string;
              status?: { type?: string };
            };
          };
          const info = e?.properties?.info;
          if (e?.type === "message.updated" && info?.sessionID === session && info.id)
            roles.set(info.id, info.role === "user" ? "owner" : "assistant");
          if (e?.type === "session.status" && e.properties?.sessionID === session) {
            receivedStatus = true;
            setWorking(e.properties.status?.type !== "idle");
          }
          if (typeof e?.properties?.part?.id === "string") live.add(e.properties.part.id);
          const role = roles.get(e?.properties?.part?.messageID ?? "") ?? "assistant";
          setParts((previous) =>
            updateParts(previous, event, session, role).map((part) => ({
              ...part,
              announce: part.announce || (part.complete && !previous.find((p) => p.id === part.id)?.complete),
            })),
          );
        });
      } catch (e) {
        if (!controller.signal.aborted && (opened === undefined || Date.now() - opened <= 10000))
          setConnectionError(errorMessage(e));
      }
      if (!controller.signal.aborted) {
        if (opened !== undefined && Date.now() - opened > 10000) attempt = 0;
        setConnected(false);
        timer = setTimeout(
          () => {
            void connect();
          },
          Math.min(30000, 1000 * 2 ** Math.min(attempt++, 5)),
        );
      }
    }
    void connect();
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [session]);
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <main className="mx-auto max-w-3xl space-y-6 px-4 py-8">
      <header className="space-y-2">
        <h1 className="text-2xl font-semibold">Operator assistant</h1>
        <p className="text-muted-foreground">OpenCode on ChatGPT · A helping hand in your garden</p>
        <a href="/">Back to Canopy</a>
      </header>
      <p>
        Assistant messages and tool results are untrusted text. Review proposed changes on the approval
        screen.
      </p>
      <a href="/#approvals-title">Open approval screen</a>
      <section aria-label="Chat session" className="flex flex-wrap items-center gap-3">
        <label htmlFor="chat-session">Session</label>
        <select
          className="rounded-md border bg-background p-2"
          id="chat-session"
          value={session}
          onChange={(e) => setSession(e.target.value)}
          disabled={busy}
        >
          <option value="">Choose a session</option>
          {sessions.map((s) => (
            <option key={s.id} value={s.id}>
              {s.title || s.id}
            </option>
          ))}
        </select>
        <Button
          disabled={busy}
          onClick={() =>
            void run(async () => {
              const created = await (await chatRequest("/session", {})).json();
              if (!/^ses_[A-Za-z0-9_]+$/.test(created.id)) throw new Error("Invalid session");
              setSessions((rows) => [
                ...rows,
                { id: created.id, title: typeof created.title === "string" ? created.title : created.id },
              ]);
              setSession(created.id);
            })
          }
        >
          New session
        </Button>
      </section>
      {session && (
        <p className="text-sm text-muted-foreground">
          {connected ? "Connected" : "Reconnecting automatically…"} {working ? "· Assistant is working…" : ""}
        </p>
      )}
      <Transcript parts={parts} />
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void run(async () => {
            await chatRequest(`/session/${session}/prompt_async`, {
              parts: [{ type: "text", text: prompt }],
            });
            setWorking(true);
            setPrompt("");
          });
        }}
      >
        <label htmlFor="chat-prompt">Message</label>
        <textarea
          className="mt-2 min-h-28 w-full rounded-md border bg-background p-3"
          aria-describedby="chat-remaining"
          id="chat-prompt"
          maxLength={8000}
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
        />
        <p id="chat-remaining" className="text-sm text-muted-foreground">
          {8000 - prompt.length} characters remaining
        </p>
        <Button type="submit" disabled={busy || !session || !prompt.trim()}>
          Send
        </Button>
        <Button
          type="button"
          disabled={!session}
          onClick={() =>
            void run(async () => {
              await chatRequest(`/session/${session}/abort`, {});
              setWorking(false);
            })
          }
        >
          Stop
        </Button>
      </form>
      {error && <p role="alert">{error}</p>}
      {connectionError && <p role="alert">{connectionError}</p>}
    </main>
  );
}
