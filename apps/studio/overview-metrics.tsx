import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";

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
let root: Root | undefined;

export function renderOverviewMetrics(props: MetricsProps): HTMLElement {
  const mounted = root ??= createRoot(grid);
  // Commit the new values before the surrounding view reattaches the grid.
  flushSync(() => mounted.render(<OverviewMetrics {...props} />));
  return grid;
}

export function clearOverviewMetrics() {
  root?.unmount();
  root = undefined;
}
