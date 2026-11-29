import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { desktopChord } from "@/lib/desktop-input";
import { Button } from "./ui/button";
import { useWorkspace } from "./workspace-page";

type Action = { keys: number[] } | { x: number; y: number; button: number };
type Status = "waiting" | "open" | "closed";
type Reply = { state: Status; session?: string; frame?: string; reason?: keyof typeof closedReasons };
const closedReasons = {
  frozen: "This machine is frozen. Thaw it before connecting.",
  stopped: "Start the workspace before opening its desktop.",
  busy: "Another workspace operation is running. Try again shortly.",
  unavailable: "The desktop is unavailable. Check that the machine is online and up to date.",
};
const inputLimit = 32;

export function WorkspaceDesktopTab({
  node,
  workspace: name,
  kind,
}: {
  node: string;
  workspace: string;
  kind: "windows" | undefined;
}) {
  const { workspace, windows } = useWorkspace(node, name);
  const isWindows = kind === "windows";
  const selected = isWindows ? windows : workspace;
  const running = selected?.state === "Running";
  const [connected, setConnected] = useState(false);
  const [status, setStatus] = useState<Status>("closed");
  const [message, setMessage] = useState("");
  const canvas = useRef<HTMLCanvasElement>(null);
  const display = useRef<HTMLButtonElement>(null);
  const disconnect = useRef<HTMLButtonElement>(null);
  const input = useRef<Action[]>([]);
  const bounds = useRef({ width: 0, height: 0 });

  useEffect(() => {
    if (!connected || !running) return;
    const abort = new AbortController();
    const path = `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/desktop`;
    let session: string | undefined;
    let pollTimer: ReturnType<typeof setTimeout> | undefined;
    let releasePoll: (() => void) | undefined;
    input.current = [];
    bounds.current = { width: 0, height: 0 };
    const request = (action: "open" | "poll" | "close", events?: Action[]) =>
      fetch(path, {
        method: "POST",
        cache: "no-store",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "x-vegetableos-desktop": "1" },
        body: JSON.stringify({ action, windows: isWindows, session, input: events }),
        ...(action === "close" ? { keepalive: true } : action === "poll" ? { signal: abort.signal } : {}),
      }).then(async (response) => {
        if (response.status === 409) throw new Error("The desktop is busy. Try again shortly.");
        if (!response.ok) throw new Error(closedReasons.unavailable);
        return (await response.json()) as Reply;
      });
    const close = () => {
      if (session) {
        void request("close").catch(() => undefined);
        session = undefined;
      }
    };
    async function run() {
      try {
        let reply = await request("open");
        session = reply.session;
        while (!abort.signal.aborted) {
          if (reply.state === "closed")
            throw new Error((reply.reason && closedReasons[reply.reason]) ?? "The desktop session ended.");
          if (!session) throw new Error(closedReasons.unavailable);
          if (reply.frame) {
            const bytes = Uint8Array.from(atob(reply.frame), (byte) => byte.charCodeAt(0));
            const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
            const screen = canvas.current;
            if (!abort.signal.aborted && screen) {
              screen.width = bitmap.width;
              screen.height = bitmap.height;
              screen.getContext("2d")?.drawImage(bitmap, 0, 0);
              bounds.current = { width: bitmap.width, height: bitmap.height };
            }
            bitmap.close();
          }
          if (abort.signal.aborted) break;
          setStatus(reply.state);
          await new Promise<void>((resolve) => {
            releasePoll = resolve;
            pollTimer = setTimeout(resolve, 240);
          });
          if (abort.signal.aborted) break;
          reply = await request("poll", input.current.splice(0, inputLimit));
        }
      } catch (error) {
        if (!abort.signal.aborted) {
          setStatus("closed");
          setConnected(false);
          setMessage(error instanceof Error ? error.message : closedReasons.unavailable);
        }
      } finally {
        close();
      }
    }
    void run();
    return () => {
      abort.abort();
      clearTimeout(pollTimer);
      releasePoll?.();
      input.current = [];
      close();
    };
  }, [connected, isWindows, name, node, running]);

  useEffect(() => {
    if (!running) setConnected(false);
  }, [running]);

  if (!selected) return null;

  function enqueue(action: Action) {
    if (status === "open" && input.current.length < inputLimit) input.current.push(action);
  }
  function keyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.code === "Escape" && event.shiftKey) {
      event.preventDefault();
      disconnect.current?.focus();
      return;
    }
    const keys = desktopChord(event);
    if (keys) {
      event.preventDefault();
      enqueue({ keys });
    }
  }
  function pointerDown(event: PointerEvent<HTMLButtonElement>) {
    const { width, height } = bounds.current;
    const button = [1, 2, 3][event.button];
    if (!width || !height || !button || !canvas.current) return;
    const rect = canvas.current.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    display.current?.focus();
    enqueue({
      x: Math.max(0, Math.min(width - 1, Math.floor(((event.clientX - rect.x) / rect.width) * width))),
      y: Math.max(0, Math.min(height - 1, Math.floor(((event.clientY - rect.y) / rect.height) * height))),
      button,
    });
  }

  return (
    <section className="panel" aria-labelledby="desktop-title">
      <div className="panel-head">
        <h2 id="desktop-title">Desktop</h2>
        <p>View the workspace screen and use its keyboard and mouse.</p>
      </div>
      <div className="terminal-bar">
        {connected ? (
          <Button
            ref={disconnect}
            type="button"
            variant="outline"
            onClick={() => {
              setConnected(false);
              setStatus("closed");
              setMessage("Disconnected.");
            }}
          >
            Disconnect
          </Button>
        ) : (
          <Button
            type="button"
            disabled={!running}
            onClick={() => {
              setMessage("");
              setStatus("waiting");
              setConnected(true);
            }}
          >
            Connect desktop
          </Button>
        )}
        {connected && status === "open" && isWindows && (
          <Button type="button" variant="outline" onClick={() => enqueue({ keys: [0x1d, 0x38, 0x153] })}>
            Send Ctrl+Alt+Delete
          </Button>
        )}
        <p className="terminal-status" role="status">
          {!running
            ? "Start the workspace to connect."
            : connected
              ? status === "open"
                ? "Connected"
                : "Connecting…"
              : message}
        </p>
      </div>
      {connected && (
        <>
          <button
            ref={display}
            className="workspace-display"
            type="button"
            aria-label="Workspace screen"
            disabled={status !== "open"}
            onKeyDown={keyDown}
            onPointerDown={pointerDown}
            onContextMenu={(event) => event.preventDefault()}
          >
            <canvas ref={canvas} width={640} height={480} />
          </button>
          <p className="terminal-status">Focus the screen to type. Press Shift+Esc to leave it.</p>
        </>
      )}
    </section>
  );
}
