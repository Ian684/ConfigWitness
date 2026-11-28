import {createRoot} from "react-dom/client";

type Metric = readonly [caption: string, count: number, target: string];

interface MetricsProps {
  entries: readonly Metric[];
  onNavigate: (target: string) => void;
}

function OverviewMetrics({entries, onNavigate}: MetricsProps) {
  return entries.map(([caption, count, target]) => (
    <button key={caption} className="metric" type="button" onClick={() => onNavigate(target)}>
      <span>{caption}</span>
      <strong>{count}</strong>
    </button>
  ));
}

const grid = document.createElement("div");
grid.className = "grid";
const root = createRoot(grid);

export function renderOverviewMetrics(props: MetricsProps): HTMLElement {
  root.render(<OverviewMetrics {...props} />);
  return grid;
}
