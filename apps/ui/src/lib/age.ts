import { useEffect, useState } from "react";

/** The current time, refreshed often enough to keep "3 min ago" honest. */
export function useNow(everyMs = 15_000) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const tick = () => setNow(Date.now());
    const timer = setInterval(tick, everyMs);
    // A tab that was asleep must not show the time it fell asleep at.
    document.addEventListener("visibilitychange", tick);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [everyMs]);
  return now;
}

const unit = (n: number, name: string) => `${n} ${name}${n === 1 ? "" : "s"}`;
/** A plain duration: "40 seconds", "3 min", "2 hours", "3 weeks". */
export function span(ms: number) {
  const seconds = Math.max(0, Math.round(ms / 1000));
  if (seconds < 60) return unit(seconds, "second");
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min`;
  if (seconds < 86400) return unit(Math.floor(seconds / 3600), "hour");
  const days = Math.floor(seconds / 86400);
  return days < 14 ? unit(days, "day") : unit(Math.floor(days / 7), "week");
}
/** How long ago an instant was: "just now", "3 min ago", "3 weeks ago". */
export function ago(thenMs: number, nowMs: number) {
  return nowMs - thenMs < 60_000 ? "just now" : `${span(nowMs - thenMs)} ago`;
}
/** The instant itself, short: a clock time today, otherwise a date and time. */
export function when(thenMs: number, nowMs: number) {
  const then = new Date(thenMs);
  const time = then.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return then.toDateString() === new Date(nowMs).toDateString()
    ? time
    : `${then.toLocaleDateString([], { day: "numeric", month: "short" })}, ${time}`;
}
