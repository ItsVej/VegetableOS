import { Icon } from "@/components/shell";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { type Part, readEvents, updateParts, visibleText } from "./-stream";

const unavailable = "Assistant is not set up or its operator service is unavailable.";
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
    )[status] ?? unavailable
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
    <section aria-label="Assistant messages" className="chat-transcript">
      {!parts.length && <p className="chat-empty">Try: “What is Corn working on?”</p>}
      {parts.map((part) => {
        const label =
          part.role === "owner"
            ? "User message"
            : part.role === "tool"
              ? ((
                  {
                    read_metrics: "Looked at machine metrics",
                    list_nodes: "Looked at your machines",
                    list_tasks: "Looked at tasks",
                    start_task: "Requested a task",
                  } as Record<string, string>
                )[part.tool ?? ""] ?? "Looked up information")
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
          <article key={part.id} data-speaker={part.role} className="chat-bubble">
            {part.type === "tool" ? (
              <details>
                <summary className="tool-row" dir="auto" style={{ unicodeBidi: "isolate" }}>
                  {label}
                </summary>
                {content}
              </details>
            ) : (
              <>
                <p className="sr-only">{label}</p>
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
export function AssistantSetup() {
  return (
    <main className="chat-page">
      <h1>Set up the Assistant</h1>
      <p role="status">
        {unavailable} Chat needs an OpenCode operator VM on the hub and a host-only chat password.
      </p>
      <ol>
        <li>
          Install the <code>opencode-operator</code> recipe as an approved change set. Review the exact
          installation and approve it with your passkey in <a href="/approvals">Approvals</a>.
        </li>
        <li>Complete the operator API and isolation checks before enabling chat ingress.</li>
        <li>
          On the hub, provision a random ASCII password (32–256 characters) at{" "}
          <code>/etc/vegetableos/operator-chat-password</code>, owned by root with mode 0600. Keep it on the
          host.
        </li>
        <li>
          Install and enable <code>veg-operator-chat-channel.service</code> as part of the approved setup,
          then restart <code>vegetableos-hub.service</code> to load the password. If already installed, check
          that the operator and channel services are running.
        </li>
      </ol>
      <p>
        <a href="https://github.com/ItsVej/VegetableOS/blob/master/recipes/opencode-operator/README.md">
          Operator installation guide
        </a>
        {" · "}
        <a href="https://github.com/ItsVej/VegetableOS/blob/master/crates/veg-hub/operator-chat/README.md">
          Chat channel and password guide
        </a>
      </p>
      <button type="button" onClick={() => window.location.reload()}>
        Check again
      </button>
    </main>
  );
}
export function Chat() {
  const [session, setSession] = useState("");
  const [sessions, setSessions] = useState<{ id: string; title: string }[]>([]);
  const [parts, setParts] = useState<Part[]>([]);
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState("");
  const [setupNeeded, setSetupNeeded] = useState(false);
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
        if (active) {
          const message = e instanceof TypeError ? unavailable : errorMessage(e);
          setError(message);
          setSetupNeeded(message === unavailable);
        }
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
          if (!receivedStatus && lastAssistant) setWorking(!lastAssistant.info?.time?.completed);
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
  if (setupNeeded) return <AssistantSetup />;
  return (
    <main className="chat-page">
      <header className="space-y-2">
        <h1 className="text-2xl font-semibold">Assistant</h1>
        <p className="text-muted-foreground">Ask about your garden or start work from a template.</p>
        <section aria-label="Chat session" className="flex flex-wrap items-center gap-3">
          <label className="sr-only" htmlFor="chat-session">
            Conversation
          </label>
          <select
            className="rounded-md border bg-background p-2"
            id="chat-session"
            value={session}
            onChange={(e) => {
              setWorking(false);
              setSession(e.target.value);
            }}
            disabled={busy}
          >
            <option value="">Conversations</option>
            {sessions.map((s) => (
              <option key={s.id} value={s.id}>
                {s.title || s.id}
              </option>
            ))}
          </select>
          <Button
            variant="outline"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const created = await (await chatRequest("/session", {})).json();
                if (!/^ses_[A-Za-z0-9_]+$/.test(created.id)) throw new Error("Invalid session");
                setSessions((rows) => [
                  ...rows,
                  { id: created.id, title: typeof created.title === "string" ? created.title : created.id },
                ]);
                setWorking(false);
                setSession(created.id);
              })
            }
          >
            <Icon name="plus" /> New conversation
          </Button>
        </section>
      </header>
      <p className="assistant-note">
        Messages and tool results are untrusted. The assistant can never approve — changes need your passkey
        in <a href="/approvals/">Approvals</a>.
      </p>
      {session && (!connected || working) && (
        <p className="chat-status">
          {[!connected && "Reconnecting…", working && "Assistant is working…"].filter(Boolean).join(" · ")}
        </p>
      )}
      <Transcript parts={parts} />
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void run(async () => {
            let current = session;
            if (!current) {
              const created = await (await chatRequest("/session", {})).json();
              if (!/^ses_[A-Za-z0-9_]+$/.test(created.id)) throw new Error("Invalid session");
              current = created.id;
              setSessions((rows) => [...rows, { id: current, title: created.title || "Conversation" }]);
              setSession(current);
            }
            await chatRequest(`/session/${current}/prompt_async`, {
              parts: [{ type: "text", text: prompt }],
            });
            setWorking(true);
            setPrompt("");
          });
        }}
      >
        <label className="sr-only" htmlFor="chat-prompt">
          Message
        </label>
        <textarea
          rows={2}
          placeholder="Message the assistant"
          aria-describedby={8000 - prompt.length < 500 ? "chat-remaining" : undefined}
          id="chat-prompt"
          maxLength={8000}
          value={prompt}
          onChange={(e) => {
            setPrompt(e.target.value);
            e.target.style.height = "auto";
            e.target.style.height = `${Math.min(e.target.scrollHeight, 240)}px`;
          }}
        />
        {8000 - prompt.length < 500 && (
          <p id="chat-remaining" className="text-sm text-muted-foreground">
            {8000 - prompt.length} characters remaining
          </p>
        )}
        <Button type="submit" className="chat-send" aria-label="Send" disabled={busy || !prompt.trim()}>
          <svg
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            aria-hidden="true"
          >
            <path d="m5 12 7-7 7 7M12 5v15" />
          </svg>
        </Button>
        {working && (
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
        )}
      </form>
      {error && <p role="alert">{error}</p>}
      {connectionError && <p role="alert">{connectionError}</p>}
    </main>
  );
}
