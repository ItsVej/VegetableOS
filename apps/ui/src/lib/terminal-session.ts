import {
  clampSize,
  fromHex,
  MAX_BUFFERED_INPUT,
  MAX_INPUT_BYTES,
  POLL_INTERVAL_MS,
  type ShellRequest,
  type ShellResponse,
  shellRequest,
  terminalFailure,
  toHex,
} from "./terminal";

export type SessionStatus = "connecting" | "waiting" | "open" | "closed";
export type SessionEvents = {
  /** Receives raw bytes. The next poll waits for the returned promise, so a slow terminal slows the stream. */
  output: (bytes: Uint8Array) => void | Promise<void>;
  status: (status: SessionStatus, message?: string) => void;
};
export type ShellSession = {
  /** False when the input was refused (not connected, or the buffer is full). Nothing is partly sent. */
  sendBytes: (bytes: Uint8Array) => boolean;
  resize: (cols: number, rows: number) => void;
  /** Aborts the stream and asks the guest to release the session, best effort. Safe to call twice. */
  close: () => void;
};

/**
 * One sequential poll loop per session: at most one request is ever in flight. Input is sent once. If a
 * request fails, its input is dropped and the session ends; nothing is replayed into a later session.
 */
export function startShellSession(
  options: {
    node: string;
    workspace: string;
    windows: boolean;
    hostKey?: string;
    cols: number;
    rows: number;
  },
  events: SessionEvents,
): ShellSession {
  const { node, workspace, windows } = options;
  const abort = new AbortController();
  const aborted = new Promise<void>((resolve) => abort.signal.addEventListener("abort", () => resolve()));
  let session: string | undefined;
  let status: SessionStatus = "connecting";
  let message: string | undefined;
  let ended = false;
  let size = clampSize(options.cols, options.rows);
  let sentSize = "";
  let queue: Uint8Array[] = [];
  let queued = 0;

  const report = (next: SessionStatus, text?: string) => {
    if (next === status && text === message) return;
    status = next;
    message = text;
    events.status(next, text);
  };
  const releaseRemote = (id: string) => {
    void shellRequest(node, workspace, { action: "close", windows, session: id }, { keepalive: true }).catch(
      () => undefined,
    );
  };
  const sizeFields = () => {
    const key = `${size.cols}x${size.rows}`;
    if (key === sentSize) return {};
    sentSize = key;
    return size;
  };
  const takeInput = () => {
    const chunk = new Uint8Array(Math.min(queued, MAX_INPUT_BYTES));
    let filled = 0;
    while (filled < chunk.length) {
      const head = queue[0] as Uint8Array;
      const part = head.subarray(0, chunk.length - filled);
      chunk.set(part, filled);
      filled += part.length;
      if (part.length === head.length) queue.shift();
      else queue[0] = head.subarray(part.length);
    }
    queued -= chunk.length;
    return chunk;
  };
  const pause = (ms: number) =>
    Promise.race([
      new Promise<void>((resolve) => {
        setTimeout(resolve, ms);
      }),
      aborted,
    ]);

  async function run() {
    try {
      let response: ShellResponse = await shellRequest(node, workspace, {
        action: "open",
        windows,
        ...(windows && options.hostKey ? { host_key: options.hostKey } : {}),
        ...sizeFields(),
      });
      for (;;) {
        session ??= response.session;
        if (abort.signal.aborted) {
          // The unmount raced the open request, so the session id only arrives now.
          if (session && response.state !== "closed") releaseRemote(session);
          return;
        }
        if (response.state !== "closed" && !session) throw new Error("terminal session");
        if (response.output) {
          const bytes = fromHex(response.output);
          if (!bytes) throw new Error("terminal output");
          await Promise.race([events.output(bytes), aborted]);
          if (abort.signal.aborted) return;
        }
        if (response.state === "closed") {
          ended = true;
          queue = [];
          queued = 0;
          report("closed", response.message);
          return;
        }
        report(response.state, response.message);
        await pause(POLL_INTERVAL_MS);
        if (abort.signal.aborted) return;
        const request: ShellRequest = {
          action: "poll",
          windows,
          session: session as string,
          ...sizeFields(),
        };
        if (status === "open" && queued > 0) request.input = toHex(takeInput());
        response = await shellRequest(node, workspace, request, { signal: abort.signal });
      }
    } catch (error) {
      if (abort.signal.aborted) return;
      ended = true;
      queue = [];
      queued = 0;
      if (session) releaseRemote(session);
      report("closed", terminalFailure(error));
    }
  }
  void run();

  return {
    sendBytes(bytes) {
      if (ended || status !== "open" || abort.signal.aborted) return false;
      if (queued + bytes.length > MAX_BUFFERED_INPUT) return false;
      if (bytes.length) {
        queue.push(bytes);
        queued += bytes.length;
      }
      return true;
    },
    resize(cols, rows) {
      size = clampSize(cols, rows);
    },
    close() {
      if (abort.signal.aborted) return;
      const finished = ended;
      ended = true;
      queue = [];
      queued = 0;
      abort.abort();
      if (!finished && session) releaseRemote(session);
    },
  };
}
