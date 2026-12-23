// Status is always a dot plus a word, never colour alone.
export function statusTone(state: string | undefined, busy = false) {
  if (busy) return "busy";
  switch (state) {
    case "Running":
      return "running";
    case "Stopped":
      return "stopped";
    case "Frozen":
    case "Frosted":
      return "frozen";
    case "Starting":
    case "Stopping":
      return "busy";
    default:
      return "unknown";
  }
}
/**
 * A frosted machine stops every agent: its workspaces are not to be taken as running, whatever
 * the VM says. The machine reports the ones it froze as "Frozen"; the owner knows that as Frosted.
 */
export const shownState = (state: string | undefined, frosted: boolean | null | undefined) =>
  frosted && (state === "Running" || state === "Frozen") ? "Frosted" : state;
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
