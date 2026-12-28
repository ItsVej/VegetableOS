import type { DesktopInput } from "./desktop-input";

export const closedReasons = {
  frozen: "This machine is frozen. Thaw it before connecting.",
  stopped: "Start the workspace before opening its desktop.",
  busy: "Another workspace operation is running. Try again shortly.",
  console_busy: "Another console viewer is connected. Close it before trying again.",
  replaced: "This machine's desktop was opened somewhere else.",
  unavailable: "The desktop is unavailable. Check that the machine is online and up to date.",
} as const;
type Reason = keyof typeof closedReasons;

export type DesktopStatus = "connecting" | "open" | "reconnecting" | "closed";
export type Area = { x: number; y: number; image: Uint8Array<ArrayBuffer> };
export type Frame = { number: number; width: number; height: number; areas: Area[] };
/** `copied`: the guest's clipboard has something new, text or not. */
export type GuestNews = {
  absolute?: boolean;
  clipboard?: boolean;
  setup?: "running" | "done" | "failed";
  copied?: boolean;
};
type Handlers = {
  status: (status: DesktopStatus, message?: string) => void;
  /** Paints a frame. The next one is asked for when this is done. */
  frame: (frame: Frame) => Promise<void>;
  /** `absolute`: the guest follows the pointer itself. `clipboard`: its agent answers. */
  guest: (state: GuestNews) => void;
  copied: (text: string) => void;
};

// The helper says something every five seconds.
const SILENCE = 15_000;
const RETRY = [0, 1_000, 2_000, 4_000, 8_000, 8_000, 8_000, 8_000, 8_000];
const STATE = 1;
const FRAME = 2;
const CLIP = 3;
const CLOSED = 5;

export function readFrame(data: DataView<ArrayBuffer>): Frame {
  const frame: Frame = {
    number: data.getUint32(1),
    width: data.getUint16(5),
    height: data.getUint16(7),
    areas: [],
  };
  let at = 9;
  while (at < data.byteLength) {
    const length = data.getUint32(at + 4);
    frame.areas.push({
      x: data.getUint16(at),
      y: data.getUint16(at + 2),
      image: new Uint8Array(data.buffer, data.byteOffset + at + 8, length),
    });
    at += 8 + length;
  }
  return frame;
}

/** One desktop on screen. A connection that drops on the road is opened again. */
export class DesktopSession {
  private readonly path: string;
  private readonly windows: boolean;
  private readonly on: Handlers;
  private socket: WebSocket | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private painting: Promise<void> = Promise.resolve();
  private attempt = 0;
  private seen = false;
  private over = false;
  private readonly page = crypto.randomUUID();

  constructor(node: string, name: string, windows: boolean, on: Handlers) {
    this.path = `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(name)}/desktop`;
    this.windows = windows;
    this.on = on;
    on.status("connecting");
    void this.open();
  }

  send(...input: DesktopInput[]) {
    if (this.socket?.readyState !== WebSocket.OPEN) return;
    for (const one of input) this.socket.send(JSON.stringify(one));
  }

  close() {
    this.over = true;
    clearTimeout(this.timer);
    this.socket?.close();
  }

  private async open() {
    try {
      const response = await fetch(this.path, {
        method: "POST",
        cache: "no-store",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json", "x-vegetableos-desktop": "1" },
        body: JSON.stringify({ windows: this.windows, page: this.page, again: this.seen }),
        signal: AbortSignal.timeout(10_000),
      });
      if (this.over) return;
      if (!response.ok) return this.lost(response.status === 409 ? "replaced" : "unavailable");
      const { session } = (await response.json()) as { session: string };
      if (this.over) return;
      this.listen(session);
    } catch {
      this.lost();
    }
  }

  private listen(session: string) {
    const url = new URL(`${this.path}?session=${encodeURIComponent(session)}`, location.href);
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(url);
    socket.binaryType = "arraybuffer";
    this.socket = socket;
    this.expect(socket);
    socket.onmessage = ({ data }) => {
      if (socket !== this.socket || this.over || !(data instanceof ArrayBuffer)) return;
      this.expect(socket);
      this.receive(socket, new DataView(data));
    };
    socket.onclose = () => {
      if (socket === this.socket) this.lost();
    };
  }

  private expect(socket: WebSocket) {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      // A phone that changed networks may never hear that the old connection ended.
      if (socket !== this.socket) return;
      this.lost();
      socket.close();
    }, SILENCE);
  }

  private receive(socket: WebSocket, data: DataView<ArrayBuffer>) {
    const text = () => new TextDecoder().decode(new Uint8Array(data.buffer, 1));
    switch (data.getUint8(0)) {
      case STATE:
        this.on.guest(JSON.parse(text()));
        break;
      case FRAME: {
        const frame = readFrame(data);
        // In order, and acknowledged once visible: that is what the machine paces itself by.
        this.painting = this.painting
          .then(() => (this.over || socket !== this.socket ? undefined : this.on.frame(frame)))
          .then(() => {
            if (this.over || socket !== this.socket) return;
            this.send({ t: "ack", frame: frame.number });
            this.attempt = 0;
            this.seen = true;
            this.on.status("open");
          })
          .catch(() => {
            // The machine believes this part is on screen. Only a new connection sends it again.
            if (socket !== this.socket) return;
            this.lost();
            socket.close();
          });
        break;
      }
      case CLIP:
        this.on.copied(text());
        break;
      case CLOSED: {
        const { reason } = JSON.parse(text()) as { reason: Reason | null };
        this.lost(reason ?? "unavailable");
        socket.close();
      }
    }
  }

  private lost(reason: Reason = "unavailable") {
    if (this.over) return;
    clearTimeout(this.timer);
    this.socket = undefined;
    const wait = RETRY[this.attempt++];
    // Only what can pass by itself is worth another try, and only after it once worked.
    const passes = reason === "unavailable" || reason === "console_busy" || reason === "busy";
    if (!this.seen || wait === undefined || !passes) {
      this.over = true;
      this.on.status("closed", closedReasons[reason]);
      return;
    }
    this.on.status("reconnecting");
    this.timer = setTimeout(() => void this.open(), wait);
  }
}
