import {useLayoutEffect, useMemo, useRef, useState} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {drawGraph, keyIdentity} from "./graph-canvas";

export interface GraphKey {
  scope: string;
  owner: string;
  name: string;
}

export interface GraphEdge {
  from: GraphKey;
  to: GraphKey;
  kind: string;
  guard: "always" | "true_in_model" | "false_in_model" | "unknown";
  evidence: string;
  source: {path: string; line: number};
}

export const keyLabel = (key: GraphKey) => key.scope + ":" + key.owner + " " + key.name;
type Direction = "forward" | "backward";

function slice(edges: readonly GraphEdge[], query: string, direction: Direction): readonly GraphEdge[] {
  const text = query.trim().toLowerCase();
  if (!text) return edges;
  const enabled = edges.filter((edge) => edge.guard !== "false_in_model");
  const matching = new Set(enabled.flatMap(({from, to}) => [from, to])
    .filter((key) => keyLabel(key).toLowerCase().includes(text)).map(keyIdentity));
  const steps = [...matching];
  const endpoints = ({from, to}: GraphEdge) => direction === "forward"
    ? [keyIdentity(from), keyIdentity(to)] : [keyIdentity(to), keyIdentity(from)];
  const index = new Map<string, string[]>();
  for (const edge of enabled) {
    const [from, to] = endpoints(edge);
    const children = index.get(from);
    if (children) children.push(to);
    else index.set(from, [to]);
  }
  for (let i = 0; i < steps.length && i < 1000; i++) {
    for (const next of index.get(steps[i]) ?? []) {
      if (matching.has(next)) continue;
      matching.add(next);
      steps.push(next);
    }
  }
  return enabled.filter((edge) => endpoints(edge).every((key) => matching.has(key)));
}

interface GraphProps {
  edges: readonly GraphEdge[];
  language: string;
  initialQuery: string;
  initialDirection: Direction;
  onFilter: (query: string, direction: Direction) => void;
  onEdge: (edge: GraphEdge) => void;
}

function DependencyGraph({edges, language, initialQuery, initialDirection, onFilter, onEdge}: GraphProps) {
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const [query, setQuery] = useState(initialQuery);
  const [direction, setDirection] = useState(initialDirection);
  const search = useRef<HTMLInputElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const drawing = useRef<ReturnType<typeof drawGraph>>(null);
  const filtered = useMemo(() => slice(edges, query, direction), [edges, query, direction]);
  const visible = useMemo(() => filtered.slice(0, 90), [filtered]);
  useLayoutEffect(() => {
    if (!canvas.current) return;
    drawing.current = drawGraph(canvas.current, visible, onEdge);
    return () => {
      drawing.current?.dispose();
      drawing.current = null;
    };
  }, [visible, onEdge]);

  function apply(text: string, nextDirection: Direction) {
    setQuery(text);
    setDirection(nextDirection);
    onFilter(text, nextDirection);
  }

  return <>
    <form className="filters" onSubmit={(event) => {
      event.preventDefault();
      apply(search.current?.value ?? "", direction);
    }}>
      <input ref={search} aria-label={tr("Filter graph by key", "依設定鍵篩選圖形")}
        placeholder={tr("Filter graph by key", "依設定鍵篩選圖形")} defaultValue={query}
        onBlur={(event) => {
          if (event.currentTarget.value !== query) apply(event.currentTarget.value, direction);
        }} />
      <button type="submit">{tr("Filter", "套用篩選")}</button>
      <select aria-label={tr("Slice direction", "追蹤方向")} value={direction}
        onChange={(event) => apply(search.current?.value ?? "", event.currentTarget.value === "backward" ? "backward" : "forward")}>
        <option value="forward">{tr("Downstream", "下游")}</option>
        <option value="backward">{tr("Upstream", "上游")}</option>
      </select>
      {visible.length > 0 && <>
        <button type="button" aria-label={tr("Zoom in", "放大")} onClick={() => drawing.current?.zoom(1.2)}>+</button>
        <button type="button" aria-label={tr("Zoom out", "縮小")} onClick={() => drawing.current?.zoom(1 / 1.2)}>−</button>
      </>}
    </form>
    <section className="card">
      <h2>{tr("Dependencies", "依賴關係")}</h2>
      {visible.length ? <canvas ref={canvas} tabIndex={0} aria-label={tr("Configuration dependency graph", "設定依賴圖")} />
        : <p className="empty">{tr("No matching connections.", "找不到符合條件的依賴。")}</p>}
      <p className="muted">{tr("Solid lines indicate observed or derived links. Dashed lines have a guard or uncertain evidence.",
        "實線代表觀察或推導的關係，虛線代表受條件限制或證據未確定。")}</p>
      {filtered.length > 90 && <p className="muted">{tr("Showing the first 90 connections.", "顯示前 90 條依賴。")}</p>}
    </section>
    {visible.length > 0 && <section className="card">
      <h2>{tr("Edge evidence", "依賴證據")}</h2>
      <div className="scroll"><table>
        <thead><tr>{["From", "To", "Guard"].map((name) => <th key={name} scope="col">{name}</th>)}</tr></thead>
        <tbody>{visible.map((edge, index) => <tr key={index}>
          <td><button type="button" onClick={() => onEdge(edge)}>{keyLabel(edge.from)}</button></td>
          <td>{keyLabel(edge.to)}</td><td>{edge.guard}</td>
        </tr>)}</tbody>
      </table></div>
    </section>}
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderDependencyGraph(props: GraphProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<DependencyGraph {...props} />));
  return panel;
}

export function clearDependencyGraph() {
  root?.unmount();
  root = undefined;
}
