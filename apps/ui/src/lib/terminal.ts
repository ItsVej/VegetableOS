import { ApiError } from "./api";

// Guest terminal protocol: one authenticated same-origin POST per action. The custom header makes the
// request non-simple, so a cross-site form or image cannot drive a shell.
export const TERMINAL_HEADER = "x-vegetableos-terminal";
export const MAX_INPUT_BYTES = 4096;
export const MAX_COLS = 512;
export const MAX_ROWS = 256;
export const POLL_INTERVAL_MS = 120;
// Typed or pasted input waits here for the sequential poll. A paste beyond this is refused whole rather
// than cut, so a command is never half-sent.
export const MAX_BUFFERED_INPUT = 65536;
const MAX_OUTPUT_HEX = 4 * 1024 * 1024;
const MAX_MESSAGE = 300;

export type ShellAction = "open" | "poll" | "close";
export type ShellRequest = {
  action: ShellAction;
  windows: boolean;
  session?: string;
  host_key?: string;
  input?: string;
  cols?: number;
  rows?: number;
};
export type ShellState = "waiting" | "open" | "closed";
export type ShellResponse = { session?: string; state: ShellState; output?: string; message?: string };

const encoder = new TextEncoder();
export const encodeText = (text: string) => encoder.encode(text);

export function toHex(bytes: Uint8Array): string {
  let out = "";
  for (const byte of bytes) out += (byte < 16 ? "0" : "") + byte.toString(16);
  return out;
}
export function fromHex(hex: string): Uint8Array | undefined {
  if (hex.length % 2 !== 0 || !/^[0-9a-f]*$/i.test(hex)) return undefined;
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return bytes;
}
export function clampSize(cols: number, rows: number) {
  const clamp = (value: number, max: number) =>
    Number.isFinite(value) ? Math.min(max, Math.max(1, Math.floor(value))) : 1;
  return { cols: clamp(cols, MAX_COLS), rows: clamp(rows, MAX_ROWS) };
}

// The Windows guest's Ed25519 host key as printed by ssh_host_ed25519_key.pub (51-byte wire blob).
const HOST_KEY = /^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$/;
/** Returns `ssh-ed25519 <base64>` without a trailing comment, or undefined when the text is not one. */
export function normalizeHostKey(text: string): string | undefined {
  const line = text.trim();
  if (/[\r\n]/.test(line)) return undefined;
  const [type, blob] = line.split(/\s+/);
  const key = `${type} ${blob}`;
  return HOST_KEY.test(key) ? key : undefined;
}

export function terminalFailure(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 401 || error.status === 403) return "Your owner session ended. Sign in again.";
    if (error.status === 404) return "Workspace not found on this machine.";
    if (error.status === 409 || error.status === 429)
      return "The machine is busy with this workspace. Try connecting again shortly.";
  }
  return "The terminal connection was lost.";
}

function parse(value: unknown): ShellResponse {
  if (typeof value !== "object" || value === null) throw new Error("terminal response");
  const body = value as Record<string, unknown>;
  const { state, session, output, message } = body;
  if (state !== "waiting" && state !== "open" && state !== "closed") throw new Error("terminal state");
  if (session !== undefined && (typeof session !== "string" || session.length > 256))
    throw new Error("terminal session");
  if (output !== undefined && (typeof output !== "string" || output.length > MAX_OUTPUT_HEX))
    throw new Error("terminal output");
  return {
    state,
    ...(session ? { session } : {}),
    ...(output ? { output } : {}),
    ...(typeof message === "string" && message ? { message: message.slice(0, MAX_MESSAGE) } : {}),
  };
}

export async function shellRequest(
  node: string,
  workspace: string,
  body: ShellRequest,
  options: { signal?: AbortSignal; keepalive?: boolean } = {},
): Promise<ShellResponse> {
  const response = await fetch(
    `/owner/nodes/${encodeURIComponent(node)}/workspaces/${encodeURIComponent(workspace)}/shell`,
    {
      method: "POST",
      credentials: "same-origin",
      cache: "no-store",
      headers: { "Content-Type": "application/json", [TERMINAL_HEADER]: "1" },
      body: JSON.stringify(body),
      ...(options.signal ? { signal: options.signal } : {}),
      ...(options.keepalive ? { keepalive: true } : {}),
    },
  );
  // Error bodies may be Cloudflare pages, so only the status is used.
  if (!response.ok) throw new ApiError(response.status);
  return parse(await response.json());
}
