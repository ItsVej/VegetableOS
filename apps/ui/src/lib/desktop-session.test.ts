import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { closedReasons, DesktopSession, type Frame, readFrame } from "./desktop-session";

class Socket {
  static readonly OPEN = 1;
  static all: Socket[] = [];
  readyState = 1;
  binaryType = "";
  sent: unknown[] = [];
  onmessage?: (event: { data: ArrayBuffer }) => void;
  onclose?: () => void;
  url: string;
  constructor(url: URL) {
    this.url = String(url);
    Socket.all.push(this);
  }
  send(text: string) {
    this.sent.push(JSON.parse(text));
  }
  close() {
    this.readyState = 3;
    this.onclose?.();
  }
  receive(...bytes: number[]) {
    this.onmessage?.({ data: new Uint8Array(bytes).buffer });
  }
  say(kind: number, text: string) {
    this.receive(kind, ...new TextEncoder().encode(text));
  }
}
// Frame 7 of a 1280 × 800 screen: one area at 64, 128 with two bytes.
const frame = [2, 0, 0, 0, 7, 5, 0, 3, 32, 0, 64, 0, 128, 0, 0, 0, 2, 8, 9];

const handlers = () => ({
  status: vi.fn(),
  frame: vi.fn((_: Frame) => Promise.resolve()),
  guest: vi.fn(),
  copied: vi.fn(),
});
const settle = () => vi.advanceTimersByTimeAsync(0);
let asked: ReturnType<typeof vi.fn>;

beforeEach(() => {
  vi.useFakeTimers();
  Socket.all = [];
  asked = vi.fn(() => Promise.resolve(Response.json({ session: "abc" })));
  vi.stubGlobal("fetch", asked);
  vi.stubGlobal("WebSocket", Socket);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function opened() {
  const on = handlers();
  const session = new DesktopSession("a", "shop", true, on);
  await settle();
  const [socket] = Socket.all as [Socket];
  return { on, session, socket };
}

it("reads every area of a frame", () => {
  const read = readFrame(new DataView(new Uint8Array([...frame, 0, 1, 0, 2, 0, 0, 0, 1, 5]).buffer));
  expect(read).toMatchObject({ number: 7, width: 1280, height: 800 });
  expect(read.areas.map(({ x, y, image }) => [x, y, ...image])).toEqual([
    [64, 128, 8, 9],
    [1, 2, 5],
  ]);
});

it("acknowledges a frame only once it is painted", async () => {
  const { on, socket } = await opened();
  expect(socket.url).toMatch(/^ws:.*\/owner\/nodes\/a\/workspaces\/shop\/desktop\?session=abc$/);
  let painted = () => {};
  on.frame.mockReturnValueOnce(
    new Promise((resolve) => {
      painted = resolve;
    }),
  );
  socket.receive(...frame);
  await settle();
  expect(socket.sent).toEqual([]);
  painted();
  await settle();
  expect(socket.sent).toEqual([{ t: "ack", frame: 7 }]);
  expect(on.status).toHaveBeenLastCalledWith("open");
});

it("passes on guest news and copied text", async () => {
  const { on, socket } = await opened();
  socket.say(1, '{"absolute":true}');
  socket.say(3, "naïve\n");
  expect(on.guest).toHaveBeenCalledWith({ absolute: true });
  expect(on.copied).toHaveBeenCalledWith("naïve\n");
});

it("connects again after the road drops it, silence included", async () => {
  const { on, socket } = await opened();
  socket.receive(...frame);
  await settle();
  await vi.advanceTimersByTimeAsync(15_000);
  expect(on.status).toHaveBeenLastCalledWith("reconnecting");
  await vi.advanceTimersByTimeAsync(1);
  expect(Socket.all).toHaveLength(2);
  // Offline for a while: it keeps trying, then says so.
  asked.mockRejectedValue(new Error("offline"));
  Socket.all[1]?.close();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(on.status).toHaveBeenLastCalledWith("closed", closedReasons.unavailable);
});

it("does not take a desktop back that was opened elsewhere", async () => {
  const { on, socket } = await opened();
  socket.receive(...frame);
  await settle();
  socket.say(5, '{"reason":"replaced"}');
  await vi.advanceTimersByTimeAsync(60_000);
  expect(on.status).toHaveBeenLastCalledWith("closed", closedReasons.replaced);
  expect(Socket.all).toHaveLength(1);
});

it("leaves the desktop to a newer page, and says so", async () => {
  const { on, socket } = await opened();
  socket.receive(...frame);
  await settle();
  asked.mockResolvedValue(new Response("", { status: 409 }));
  socket.close();
  await vi.advanceTimersByTimeAsync(1);
  const [first, again] = asked.mock.calls.map(([, init]) => JSON.parse(init.body));
  expect(first).toMatchObject({ windows: true, again: false });
  expect(again).toEqual({ ...first, again: true });
  expect(on.status).toHaveBeenLastCalledWith("closed", closedReasons.replaced);
});

it("asks for a whole new screen when it cannot paint a part", async () => {
  const { on, socket } = await opened();
  socket.receive(...frame);
  await settle();
  on.frame.mockRejectedValueOnce(new Error("bad image"));
  socket.receive(...frame);
  await vi.advanceTimersByTimeAsync(1);
  expect(socket.sent).toHaveLength(1);
  expect(Socket.all).toHaveLength(2);
});

it("says at once why a first connection failed, and nothing after leaving", async () => {
  const { on, session, socket } = await opened();
  socket.say(5, '{"reason":"stopped"}');
  expect(on.status).toHaveBeenLastCalledWith("closed", closedReasons.stopped);
  on.status.mockClear();
  session.close();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(on.status).not.toHaveBeenCalled();
});
