import { cleanup, render, screen } from "@testing-library/react";
import { Gauge } from "./machine-metrics";
afterEach(cleanup);
it("shows a labelled latest reading without a sparkline", () => {
  const { container } = render(
    <Gauge
      name="cpu_percent"
      points={[
        { observed_at: 1, metrics: { cpu_percent: 30 } },
        { observed_at: 2, metrics: { cpu_percent: 18 } },
      ]}
    />,
  );
  expect(screen.getByRole("meter", { name: "CPU (%)" })).toHaveValue(18);
  expect(screen.getByText("CPU: 18%")).toBeVisible();
  expect(container.querySelector("svg")).toBeNull();
});
it("shows unavailable instead of a fabricated zero", () => {
  render(<Gauge name="cpu_percent" points={[]} />);
  expect(screen.getByText("CPU (%): unavailable")).toBeVisible();
});
