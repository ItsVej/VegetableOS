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
export function Gauge({ name, points }: { name: string; points: Point[] }) {
  const last = points
    .map((p) => p.metrics[name])
    .filter((v): v is number => v !== undefined && Number.isFinite(v))
    .at(-1);
  if (last === undefined) return <p className="metric-unavailable">{labels[name] ?? name}: unavailable</p>;
  const battery = name === "battery_percent";
  return (
    <div className={`metric-card${battery && last <= 20 ? " attention" : ""}`}>
      <p>
        {names[name] ?? name}: {Math.round(last)}%
      </p>
      <meter
        aria-label={labels[name] ?? name}
        min={0}
        max={100}
        value={last}
        low={battery ? 20 : 80}
        high={battery ? 25 : 95}
        optimum={battery ? 100 : 0}
      />
    </div>
  );
}
