import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { desktopChord } from "@/lib/desktop-input";
import { Button } from "./ui/button";
import { useWorkspace } from "./workspace-page";

type Relative = { dx: number; dy: number; button: number };
type Action = { keys: number[] } | { x: number; y: number; button: number } | Relative;
type Status = "waiting" | "open" | "closed";
type Reply = {
  state: Status;
  session?: string;
  frame?: string;
  input_busy?: boolean;
  frame_too_large?: boolean;
  reason?: keyof typeof closedReasons;
};
const closedReasons = {
  frozen: "This machine is frozen. Thaw it before connecting.",
  stopped: "Start the workspace before opening its desktop.",
  busy: "Another workspace operation is running. Try again shortly.",
  console_busy: "Another console viewer is connected. Close it before trying again.",
  unavailable: "The desktop is unavailable. Check that the machine is online and up to date.",
};
const inputLimit = 32;
const clampMotion = (value: number) => Math.max(-2048, Math.min(2048, value));
// A route change can remount this component before the old session finishes closing.
const closingByNode = new Map<string, Promise<void>>();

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
  const [frameTooLarge, setFrameTooLarge] = useState(false);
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
    const surface = display.current;
    const previous = closingByNode.get(node);
    let pending: Action[] = [];
    input.current = [];
    bounds.current = { width: 0, height: 0 };
    const request = (action: "open" | "poll" | "close", events?: Action[]) => {
      const timeout = AbortSignal.timeout(5_000);
      return fetch(path, {
        method: "POST",
        cache: "no-store",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "x-vegetableos-desktop": "1" },
        body: JSON.stringify({ action, windows: isWindows, session, input: events }),
        keepalive: action === "close",
        signal: action === "poll" ? AbortSignal.any([abort.signal, timeout]) : timeout,
      }).then(async (response) => {
        if (response.status === 409) throw new Error("The desktop is busy. Try again shortly.");
        if (!response.ok) throw new Error(closedReasons.unavailable);
        return (await response.json()) as Reply;
      });
    };
    const close = async () => {
      if (!session) return;
      const release = request("close");
      session = undefined;
      await release.catch(() => undefined);
    };
    async function run() {
      try {
        await previous;
        if (abort.signal.aborted) return;
        let reply = await request("open");
        session = reply.session;
        while (!abort.signal.aborted) {
          if (reply.state === "closed")
            throw new Error((reply.reason && closedReasons[reply.reason]) ?? "The desktop session ended.");
          if (!session) throw new Error(closedReasons.unavailable);
          if (!reply.input_busy) pending = [];
          if (reply.frame_too_large) {
            input.current = [];
            pending = [];
            const screen = canvas.current;
            if (screen) screen.getContext("2d")?.clearRect(0, 0, screen.width, screen.height);
            bounds.current = { width: 0, height: 0 };
            if (surface && document.pointerLockElement === surface) document.exitPointerLock();
          }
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
          setFrameTooLarge(reply.frame_too_large === true);
          setStatus(reply.state);
          await new Promise<void>((resolve) => {
            releasePoll = resolve;
            pollTimer = setTimeout(resolve, 240);
          });
          if (abort.signal.aborted) break;
          if (reply.state === "open" && !pending.length) pending = input.current.splice(0, inputLimit);
          reply = await request("poll", reply.state === "open" ? pending : []);
        }
      } catch (error) {
        if (!abort.signal.aborted) {
          setStatus("closed");
          setConnected(false);
          setMessage(error instanceof Error ? error.message : closedReasons.unavailable);
        }
      } finally {
        await close();
      }
    }
    const task = run();
    return () => {
      abort.abort();
      clearTimeout(pollTimer);
      releasePoll?.();
      input.current = [];
      if (surface && document.pointerLockElement === surface) document.exitPointerLock();
      const closing = Promise.all([task, close()]).then(() => {
        if (closingByNode.get(node) === closing) closingByNode.delete(node);
      });
      closingByNode.set(node, closing);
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
      if (document.pointerLockElement === display.current) document.exitPointerLock();
      disconnect.current?.focus();
      return;
    }
    const keys = desktopChord(event);
    if (keys) {
      event.preventDefault();
      if (!event.repeat) enqueue({ keys });
    }
  }
  function pointerDown(event: PointerEvent<HTMLButtonElement>) {
    const { width, height } = bounds.current;
    const button = [1, 2, 3][event.button];
    const surface = display.current;
    if (!width || !height || !button || !canvas.current || !surface) return;
    surface.focus();
    if (isWindows) {
      if (document.pointerLockElement === surface) {
        enqueue({ dx: 0, dy: 0, button });
      } else if (button === 1 && typeof surface.requestPointerLock === "function") {
        void Promise.resolve(surface.requestPointerLock()).catch(() => {
          setMessage("This browser could not capture the mouse.");
        });
      }
      return;
    }
    const rect = canvas.current.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    enqueue({
      x: Math.max(0, Math.min(width - 1, Math.floor(((event.clientX - rect.x) / rect.width) * width))),
      y: Math.max(0, Math.min(height - 1, Math.floor(((event.clientY - rect.y) / rect.height) * height))),
      button,
    });
  }
  function pointerMove(event: PointerEvent<HTMLButtonElement>) {
    if (!isWindows || document.pointerLockElement !== display.current) return;
    const dx = Math.round(event.movementX);
    const dy = Math.round(event.movementY);
    if (!dx && !dy) return;
    const last = input.current.at(-1);
    if (last && "dx" in last && last.button === 0) {
      last.dx = clampMotion(last.dx + dx);
      last.dy = clampMotion(last.dy + dy);
    } else {
      enqueue({ dx: clampMotion(dx), dy: clampMotion(dy), button: 0 });
    }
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
              setFrameTooLarge(false);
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
              ? frameTooLarge
                ? "Waiting for a smaller screen image. Canopy will retry automatically."
                : status === "open"
                  ? message || "Connected"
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
            onPointerMove={pointerMove}
            onContextMenu={(event) => event.preventDefault()}
          >
            <canvas ref={canvas} width={640} height={480} />
          </button>
          <p className="terminal-status">
            {isWindows
              ? "Click the screen to capture the mouse. Press Esc to release it."
              : "Focus the screen to type. Press Shift+Esc to leave it."}
          </p>
        </>
      )}
    </section>
  );
}
