// Status is always a dot plus a word, never colour alone.
export function statusTone(state: string | undefined, busy = false) {
  if (busy) return "busy";
  switch (state) {
    case "Running":
      return "running";
    case "Stopped":
      return "stopped";
    case "Frozen":
      return "frozen";
    case "Starting":
    case "Stopping":
      return "busy";
    default:
      return "unknown";
  }
}
export function StatusPill({
  state,
  busy = false,
  busyLabel,
  className = "",
}: {
  state?: string | null;
  busy?: boolean;
  busyLabel?: string;
  className?: string;
}) {
  const tone = statusTone(state ?? undefined, busy);
  return (
    <span className={`status-pill ${className}`.trim()} data-tone={tone}>
      <span className="status-pill-dot" aria-hidden="true" />
      {busy ? (busyLabel ?? "Working…") : state || "Unknown"}
    </span>
  );
}
