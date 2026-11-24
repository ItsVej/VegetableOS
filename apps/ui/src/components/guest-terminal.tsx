import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef, useState } from "react";
import { startShellSession, type SessionStatus } from "@/lib/terminal-session";
import { clampSize, encodeText } from "@/lib/terminal";

// Loaded on Connect, so the terminal code stays out of the dashboard bundle.
// The CSP (style-src 'self', trusted types) forbids the inline <style> elements and style attributes of
// xterm's DOM renderer. The WebGL renderer draws to a canvas without them, including 24-bit colour. If
// WebGL is unavailable the DOM renderer is used with the static rules in index.css.
const FONT = '"Vej Mono", ui-monospace, Menlo, Consolas, monospace';
const THEME = {
  background: "#101713",
  foreground: "#e3eae5",
  cursor: "#cfe8d4",
  cursorAccent: "#101713",
  selectionBackground: "#3d5f4a",
  black: "#1c2620",
  red: "#e8907f",
  green: "#8fcf9b",
  yellow: "#e3c872",
  blue: "#8ab4e8",
  magenta: "#d4a0e0",
  cyan: "#7fd0cf",
  white: "#d5ddd7",
  brightBlack: "#6b7a70",
  brightRed: "#f2a898",
  brightGreen: "#a9e0b3",
  brightYellow: "#efd98f",
  brightBlue: "#a6c8f2",
  brightMagenta: "#e3b9ec",
  brightCyan: "#9be0df",
  brightWhite: "#f4f8f5",
};

export default function GuestTerminal({
  node,
  workspace,
  windows,
  hostKey,
  returnFocus,
  onStatus,
}: {
  node: string;
  workspace: string;
  windows: boolean;
  hostKey?: string;
  returnFocus: () => void;
  onStatus: (status: SessionStatus, message?: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const report = useRef(onStatus);
  report.current = onStatus;
  const [notice, setNotice] = useState("");

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const term = new Terminal({
      cursorBlink: true,
      fontFamily: FONT,
      fontSize: 14,
      scrollback: 5000,
      macOptionIsMeta: true,
      theme: THEME,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(element);
    term.attachCustomKeyEventHandler((event) => {
      if (event.key !== "Escape" || !event.shiftKey) return true;
      if (event.type === "keydown") {
        event.preventDefault();
        returnFocus();
      }
      return false;
    });
    try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => webgl.dispose());
      term.loadAddon(webgl);
    } catch {
      // No WebGL2 here: the DOM renderer and its static stylesheet take over.
    }
    const fitNow = () => {
      const size = fit.proposeDimensions();
      if (!size) return;
      const { cols, rows } = clampSize(size.cols, size.rows);
      if (cols >= 2 && (cols !== term.cols || rows !== term.rows)) term.resize(cols, rows);
    };
    fitNow();
    let frame = 0;
    const scheduleFit = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(fitNow);
    };
    const observer = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(scheduleFit);
    observer?.observe(element);
    window.addEventListener("resize", scheduleFit);
    // Measure again once the brand mono font is ready, or the first cell width is the fallback font's.
    let disposed = false;
    void document.fonts
      ?.load(`14px ${FONT}`)
      .then(() => {
        if (disposed) return;
        term.clearTextureAtlas();
        scheduleFit();
      })
      .catch(() => undefined);

    let open = false;
    const session = startShellSession(
      { node, workspace, windows, ...(hostKey ? { hostKey } : {}), cols: term.cols, rows: term.rows },
      {
        // Raw bytes keep a UTF-8 character that is split between two polls intact.
        output: (bytes) => new Promise<void>((resolve) => term.write(bytes, resolve)),
        status: (status, message) => {
          open = status === "open";
          if (open) term.focus();
          report.current(status, message);
        },
      },
    );
    const send = (bytes: Uint8Array) => {
      if (!open) return;
      setNotice(session.sendBytes(bytes) ? "" : "That input was too large to send and was ignored.");
    };
    const subscriptions = [
      term.onData((text) => send(encodeText(text))),
      term.onBinary((text) => send(Uint8Array.from(text, (char) => char.charCodeAt(0) & 255))),
      term.onResize(({ cols, rows }) => session.resize(cols, rows)),
    ];
    const leave = () => session.close();
    window.addEventListener("pagehide", leave);
    return () => {
      disposed = true;
      window.removeEventListener("pagehide", leave);
      window.removeEventListener("resize", scheduleFit);
      cancelAnimationFrame(frame);
      observer?.disconnect();
      for (const subscription of subscriptions) subscription.dispose();
      session.close();
      term.dispose();
    };
  }, [node, workspace, windows, hostKey, returnFocus]);

  return (
    <>
      <div className="guest-terminal-frame">
        <section className="guest-terminal" ref={host} aria-label="Workspace terminal" />
      </div>
      <p className="terminal-status">Press Shift+Esc to move focus out of the terminal.</p>
      {notice && <p role="status">{notice}</p>}
    </>
  );
}
