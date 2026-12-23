type Point = { observed_at: number; metrics: Record<string, number> };
const labels: Record<string, string> = {
  cpu_percent: "CPU (%)",
  memory_percent: "Memory (%)",
  pool_data_percent: "Pool data (%)",
  battery_percent: "Battery (%)",
};
const names: Record<string, string> = {
  cpu_percent: "CPU",
  memory_percent: "RAM",
  pool_data_percent: "Disk",
  battery_percent: "Battery",
};
/** Readings older than this are history, not the machine's state. Machines report every minute. */
const FRESH_SECONDS = 600;
/** Epoch seconds of the newest reading when it is too old to show as current, else undefined. */
export function staleReadingsAt(points: Point[], nowMs: number) {
  const last = points.at(-1)?.observed_at;
  return last !== undefined && nowMs / 1000 - last > FRESH_SECONDS ? last : undefined;
}
export function Gauge({ name, points }: { name: string; points: Point[] }) {
  const last = points
    .map((p) => p.metrics[name])
    .filter((v): v is number => v !== undefined && Number.isFinite(v))
    .at(-1);
  if (last === undefined) return <p className="metric-unavailable">{names[name] ?? name}: unavailable</p>;
  const battery = name === "battery_percent";
  // Nearly full, or nearly flat: the one time a reading asks to be looked at.
  const attention = battery ? last <= 20 : last >= 80;
  return (
    <div className={`metric-card${attention ? " attention" : ""}`}>
      <p>
        {names[name] ?? name}: {Math.round(last)}%
      </p>
      <meter
        className="sr-only"
        aria-label={labels[name] ?? name}
        min={0}
        max={100}
        value={last}
        low={battery ? 20 : 80}
        high={battery ? 25 : 95}
        optimum={battery ? 100 : 0}
      />
      {/* The visual bar; the meter above carries the value for assistive technology. */}
      <span className="meter-track" aria-hidden="true">
        <span className="meter-fill" style={{ inlineSize: `${Math.max(2, Math.min(100, last))}%` }} />
      </span>
    </div>
  );
}
