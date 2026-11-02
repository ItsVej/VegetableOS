// SSE frames can cross arbitrary UTF-8, CRLF and network chunk boundaries.
export async function readEvents(response: Response, signal: AbortSignal, receive: (event: unknown) => void) {
  if (!response.ok || !response.body) throw new Error("Chat stream unavailable.");
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let pending = "";
  let skipping = false;
  const cancel = () => {
    void reader.cancel();
  };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    while (!signal.aborted) {
      const { done, value } = await reader.read();
      if (done) break;
      pending += decoder.decode(value, { stream: true });
      while (true) {
        const frame = /\r?\n\r?\n/.exec(pending);
        if (!frame) break;
        const block = pending.slice(0, frame.index);
        pending = pending.slice(frame.index + frame[0].length);
        if (!skipping && block.length <= 256 * 1024 && !signal.aborted) {
          const data = block
            .split(/\r?\n/)
            .filter((line) => line.startsWith("data:"))
            .map((line) => line.slice(5).replace(/^ /, ""))
            .join("\n");
          let event: unknown;
          try {
            event = JSON.parse(data);
          } catch {
            continue;
          }
          receive(event);
        }
        skipping = false;
      }
      if (pending.length > 256 * 1024) {
        skipping = true;
        // Retain delimiter fragments, but never the oversized frame.
        pending = pending.slice(-3);
      }
    }
  } finally {
    signal.removeEventListener("abort", cancel);
    await reader.cancel();
    reader.releaseLock();
  }
}
export type Part = {
  id: string;
  messageID?: string | undefined;
  text: string;
  role: "owner" | "assistant" | "tool";
  type: "text" | "tool";
  tool?: string | undefined;
  complete: boolean;
  announce?: boolean | undefined;
};
export function updateParts(
  parts: Part[],
  event: unknown,
  session: string,
  role: Part["role"] = "assistant",
): Part[] {
  const e = event as {
    type?: string;
    properties?: {
      info?: { id?: string; sessionID?: string; role?: string; time?: { completed?: number } };
      part?: {
        id?: string;
        messageID?: string | undefined;
        sessionID?: string;
        type?: string;
        text?: string;
        tool?: string | undefined;
        time?: { end?: number };
        state?: { status?: string };
      };
      sessionID?: string;
      partID?: string;
      field?: string;
      delta?: string;
    };
  };
  const p = e?.properties;
  const info = p?.info;
  if (e?.type === "message.updated" && info?.sessionID === session) {
    return parts.map((row) =>
      row.messageID === info.id
        ? {
            ...row,
            role: row.type === "tool" ? "tool" : info.role === "user" ? "owner" : "assistant",
            complete: row.complete || !!info.time?.completed,
          }
        : row,
    );
  }
  const part = p?.part;
  if (e?.type === "message.part.updated" && part?.sessionID === session && typeof part.id === "string") {
    if (part.type !== "text" && part.type !== "tool") return parts;
    const previous = parts.find((row) => row.id === part.id);
    const text =
      part.type === "text"
        ? typeof part.text === "string"
          ? part.text
          : ""
        : (JSON.stringify(part.state) ?? "");
    const next: Part = {
      id: part.id,
      messageID: part.messageID,
      text: text.slice(0, 256 * 1024),
      role: part.type === "tool" ? "tool" : (previous?.role ?? role),
      type: part.type,
      tool: part.type === "tool" ? (part.tool ?? "Tool") : undefined,
      announce: previous?.announce,
      complete:
        !!part.time?.end ||
        part.state?.status === "completed" ||
        part.state?.status === "error" ||
        role === "owner",
    };
    return previous ? parts.map((row) => (row.id === part.id ? next : row)) : [...parts, next].slice(-200);
  }
  if (
    e?.type === "message.part.delta" &&
    p?.sessionID === session &&
    p.field === "text" &&
    typeof p.delta === "string"
  ) {
    const delta = p.delta;
    return parts.map((row) =>
      row.id === p.partID ? { ...row, complete: false, text: (row.text + delta).slice(0, 256 * 1024) } : row,
    );
  }
  return parts;
}
export function visibleText(text: string) {
  return text.replace(/[\p{Cc}\p{Cf}]/gu, (char) =>
    char === "\n" || char === "\t"
      ? char
      : `[U+${char.codePointAt(0)?.toString(16).toUpperCase().padStart(4, "0")}]`,
  );
}
