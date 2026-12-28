import {
  type ClipboardEvent,
  type FormEvent,
  type KeyboardEvent,
  type PointerEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { buttonMask, edited, isModifier, isPaste, macShortcut, paste, scancode } from "@/lib/desktop-input";
import { DesktopSession, type DesktopStatus, type Frame } from "@/lib/desktop-session";
import { Button } from "./ui/button";
import { useWorkspace } from "./workspace-page";

const clampMotion = (value: number) => Math.max(-2048, Math.min(2048, Math.round(value)));
const mac = /Mac|iPhone|iPad/.test(navigator.platform);
const WHEEL_STEP = 60;
const MAX_TEXT = 512 * 1024;
/** How long after the owner did something in the guest its copy can still be theirs. */
const OWN_COPY = 5_000;
/** Something for a phone's backspace to delete: an empty field reports nothing. */
const FILLER = "        ";

type Guest = { absolute: boolean; clipboard: boolean; setup?: "running" | "done" | "failed" };
const unknownGuest: Guest = { absolute: false, clipboard: false };

async function paint(canvas: HTMLCanvasElement, frame: Frame) {
  const images = await Promise.all(
    frame.areas.map(({ image }) => createImageBitmap(new Blob([image], { type: "image/webp" }))),
  );
  if (canvas.width !== frame.width || canvas.height !== frame.height) {
    canvas.width = frame.width;
    canvas.height = frame.height;
  }
  const context = canvas.getContext("2d");
  images.forEach((image, index) => {
    const area = frame.areas[index];
    if (area) context?.drawImage(image, area.x, area.y);
    image.close();
  });
}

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
  const [status, setStatus] = useState<DesktopStatus>("closed");
  const [message, setMessage] = useState("");
  const [guest, setGuest] = useState<Guest>(unknownGuest);
  const [copied, setCopied] = useState<string>();
  const canvas = useRef<HTMLCanvasElement>(null);
  const keyboard = useRef<HTMLTextAreaElement>(null);
  const disconnect = useRef<HTMLButtonElement>(null);
  const session = useRef<DesktopSession>(undefined);
  const move = useRef<{ x: number; y: number; dx: number; dy: number; buttons: number }>(undefined);
  const wheel = useRef(0);
  const held = useRef(new Set<number>());
  const typing = useRef(FILLER);
  const named = useRef(false);
  const acted = useRef(Number.NEGATIVE_INFINITY);
  // Who copied last, and the last text both sides had. Pasting older text would undo a copy.
  const clip = useRef<{ guest: boolean; text?: string | undefined }>({ guest: false });
  const open = connected && status === "open";

  useEffect(() => {
    if (!connected || !running) return;
    setGuest(unknownGuest);
    setCopied(undefined);
    const current = new DesktopSession(node, name, isWindows, {
      status: (next, text = "") => {
        setStatus(next);
        // The guest forgets the owner's text when a connection ends.
        if (next !== "open") clip.current = { guest: false };
        if (next !== "closed") return;
        setMessage(text);
        setConnected(false);
      },
      frame: async (frame) => {
        if (canvas.current) await paint(canvas.current, frame);
      },
      guest: ({ copied: news, ...state }) => {
        if (news) clip.current.guest = true;
        setGuest((before) => ({ ...before, ...state }));
      },
      copied: (text) => {
        // A program that copies by itself, or a browser that refuses, leaves it to a button.
        if (performance.now() - acted.current > OWN_COPY) return setCopied(text);
        navigator.clipboard.writeText(text).then(
          () => {
            clip.current.text = text;
            setCopied(undefined);
          },
          () => setCopied(text),
        );
      },
    });
    session.current = current;
    return () => {
      current.close();
      session.current = undefined;
      if (document.pointerLockElement) document.exitPointerLock();
    };
  }, [connected, isWindows, name, node, running]);

  useEffect(() => {
    if (!running) setConnected(false);
  }, [running]);

  useEffect(() => {
    if (!open) return;
    keyboard.current?.focus({ preventScroll: true });
    keyboard.current?.setSelectionRange(FILLER.length, FILLER.length);
    typing.current = FILLER;
  }, [open]);

  const absolute = useRef(false);
  useEffect(() => {
    absolute.current = guest.absolute;
    // A captured pointer has no place on the screen, which is what the guest now wants to know.
    if (guest.absolute && document.pointerLockElement) document.exitPointerLock();
  }, [guest.absolute]);

  useEffect(() => {
    // Only elsewhere can the owner have copied something newer than the guest did.
    const back = () => {
      clip.current.guest = false;
    };
    const lock = () => {
      if (document.pointerLockElement) {
        if (absolute.current) document.exitPointerLock();
        return setMessage("");
      }
      // The button may come up where the page no longer hears it.
      move.current = undefined;
      held.current.clear();
      session.current?.send({ t: "release" });
    };
    window.addEventListener("focus", back);
    document.addEventListener("pointerlockchange", lock);
    return () => {
      window.removeEventListener("focus", back);
      document.removeEventListener("pointerlockchange", lock);
    };
  }, []);

  useEffect(() => {
    const screen = canvas.current;
    if (!screen || !open) return;
    // React listens passively to the wheel, and then the page would scroll along.
    const turn = (event: WheelEvent) => {
      event.preventDefault();
      wheel.current += event.deltaMode === 0 ? event.deltaY : event.deltaY * 40;
      while (Math.abs(wheel.current) >= WHEEL_STEP) {
        session.current?.send({ t: "wheel", up: wheel.current < 0 });
        wheel.current -= Math.sign(wheel.current) * WHEEL_STEP;
      }
    };
    screen.addEventListener("wheel", turn, { passive: false });
    return () => screen.removeEventListener("wheel", turn);
  }, [open]);

  if (!selected) return null;

  function keyDown(event: KeyboardEvent) {
    if (event.code === "Escape" && event.shiftKey) {
      event.preventDefault();
      if (document.pointerLockElement) document.exitPointerLock();
      disconnect.current?.focus();
      return;
    }
    acted.current = performance.now();
    named.current = scancode(event.code) !== undefined;
    // The browser's paste event follows, with the text.
    if (guest.clipboard && isPaste(event, mac)) return;
    const shortcut = mac && macShortcut(event, held.current);
    if (shortcut) {
      event.preventDefault();
      session.current?.send(...shortcut);
      return;
    }
    const code = scancode(event.code);
    // A phone's keyboard names no key; its text arrives as input.
    if (code === undefined || (mac && event.key === "Meta")) return;
    event.preventDefault();
    if (isModifier(code)) held.current.add(code);
    session.current?.send({ t: "key", code, down: true });
  }
  function keyUp(event: KeyboardEvent) {
    const code = scancode(event.code);
    if (code === undefined) return;
    held.current.delete(code);
    session.current?.send({ t: "key", code, down: false });
  }
  function pasted(event: ClipboardEvent) {
    event.preventDefault();
    const bytes = new TextEncoder().encode(event.clipboardData.getData("text/plain"));
    if (bytes.length > MAX_TEXT) return setMessage("This text is too long to paste. The limit is 512 KB.");
    setMessage("");
    const text = new TextDecoder().decode(bytes);
    const older = !text || clip.current.guest || text === clip.current.text;
    session.current?.send(...paste(older ? undefined : text, held.current));
    if (!older) clip.current.text = text;
  }
  function typedText(event: FormEvent<HTMLTextAreaElement>) {
    const field = event.currentTarget;
    acted.current = performance.now();
    // An input method composes from keys that the guest already got.
    if (!named.current) session.current?.send(...edited(typing.current, field.value));
    typing.current = field.value;
    // While a phone composes a word it still needs the text it wrote.
    if (!(event.nativeEvent as InputEvent).isComposing) refill(field);
  }
  function refill(field: HTMLTextAreaElement) {
    field.value = FILLER;
    typing.current = FILLER;
  }

  function place(event: PointerEvent) {
    const screen = canvas.current;
    const rect = screen?.getBoundingClientRect();
    if (!screen || !rect?.width || !rect.height) return;
    const within = (value: number, size: number) => Math.max(0, Math.min(size - 1, Math.floor(value * size)));
    return {
      x: within((event.clientX - rect.x) / rect.width, screen.width),
      y: within((event.clientY - rect.y) / rect.height, screen.height),
    };
  }
  function flush() {
    const waiting = move.current;
    move.current = undefined;
    if (!waiting) return;
    const { x, y, dx, dy, buttons } = waiting;
    session.current?.send(
      guest.absolute
        ? { t: "point", x, y, buttons }
        : { t: "move", dx: clampMotion(dx), dy: clampMotion(dy), buttons },
    );
  }
  function pointer(event: PointerEvent<HTMLCanvasElement>) {
    if (!open) return;
    const screen = event.currentTarget;
    if (event.type === "pointerdown") {
      acted.current = performance.now();
      event.preventDefault();
      keyboard.current?.focus({ preventScroll: true });
      if (guest.absolute) screen.setPointerCapture(event.pointerId);
      else if (document.pointerLockElement !== screen) {
        const refused = () => setMessage("This browser could not capture the mouse.");
        if (!screen.requestPointerLock) return refused();
        void Promise.resolve(screen.requestPointerLock()).catch(refused);
        return;
      }
    }
    if (!guest.absolute && document.pointerLockElement !== screen) return;
    const at = place(event);
    if (!at) return;
    const moving = event.type === "pointermove";
    // Movement waits for the next screen refresh; a button goes at once, after where it happened.
    if (!moving) flush();
    const scheduled = move.current !== undefined;
    move.current = {
      ...at,
      dx: (move.current?.dx ?? 0) + (moving ? event.movementX : 0),
      dy: (move.current?.dy ?? 0) + (moving ? event.movementY : 0),
      buttons: buttonMask(event.buttons),
    };
    if (!moving) flush();
    else if (!scheduled) requestAnimationFrame(flush);
  }

  const statusText = () => {
    if (!running) return "Start the workspace to connect.";
    if (!connected) return message;
    if (status === "reconnecting") return "The connection dropped. Connecting again…";
    if (status !== "open") return "Connecting…";
    if (message) return message;
    if (guest.setup === "running" && !guest.clipboard)
      return "Connected. Setting up copy and paste; this takes a few minutes the first time.";
    if (guest.setup === "failed" && !guest.clipboard)
      return "Connected. Copy and paste could not be set up; Canopy tries again next time you connect.";
    return "Connected";
  };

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
              setStatus("connecting");
              setConnected(true);
            }}
          >
            Connect desktop
          </Button>
        )}
        {open && isWindows && (
          <Button
            type="button"
            variant="outline"
            onClick={() => {
              const keys = [0x1d, 0x38, 0x153];
              session.current?.send(...keys.map((code) => ({ t: "key" as const, code, down: true })), {
                t: "release",
              });
              keyboard.current?.focus({ preventScroll: true });
            }}
          >
            Send Ctrl+Alt+Delete
          </Button>
        )}
        {open && copied !== undefined && (
          <Button
            type="button"
            onClick={() =>
              void navigator.clipboard.writeText(copied).then(
                () => {
                  clip.current.text = copied;
                  setCopied(undefined);
                  setMessage("");
                },
                () => setMessage("This browser did not allow copying."),
              )
            }
          >
            Copy text from the workspace
          </Button>
        )}
        <p className="terminal-status" role="status">
          {statusText()}
        </p>
      </div>
      {connected && (
        <>
          <div className="workspace-display" data-open={open}>
            <canvas
              ref={canvas}
              width={640}
              height={480}
              onPointerDown={pointer}
              onPointerMove={pointer}
              onPointerUp={pointer}
              onPointerCancel={() => {
                move.current = undefined;
                session.current?.send({ t: "release" });
              }}
              onContextMenu={(event) => event.preventDefault()}
            />
            {/* Holds the keyboard: browsers hand pasted text, and phones their keyboard, to a text field. */}
            <textarea
              ref={keyboard}
              aria-label="Workspace screen"
              aria-describedby="desktop-hint"
              defaultValue={FILLER}
              autoCapitalize="off"
              autoComplete="off"
              autoCorrect="off"
              spellCheck={false}
              disabled={!open}
              onKeyDown={keyDown}
              onKeyUp={keyUp}
              onPaste={pasted}
              onInput={typedText}
              onCompositionEnd={(event) => refill(event.currentTarget)}
              onBlur={() => {
                held.current.clear();
                session.current?.send({ t: "release" });
              }}
            />
          </div>
          <p className="terminal-status" id="desktop-hint">
            {guest.absolute
              ? "Click the screen to type. Press Shift+Esc to leave it."
              : "Click the screen to capture the mouse. Press Esc to release it, or Shift+Esc to leave the screen."}
            {guest.clipboard && ` Copy and paste text with ${mac ? "⌘C and ⌘V" : "Ctrl+C and Ctrl+V"}.`}
          </p>
        </>
      )}
    </section>
  );
}
