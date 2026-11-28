import {Graph, layout, type EdgeLabel, type GraphLabel, type NodeLabel, type Point} from "@dagrejs/dagre";
import type {GraphEdge, GraphKey} from "./dependency-graph";

export const keyIdentity = (key: GraphKey) => JSON.stringify([key.scope, key.owner, key.name]);

export function drawGraph(canvas: HTMLCanvasElement, edges: readonly GraphEdge[], onEdge: (edge: GraphEdge) => void) {
  const context = canvas.getContext("2d");
  if (!context) return null;
  const keys = new Map<string, GraphKey>();
  const firstEdge = new Map<string, GraphEdge>();
  const graph = new Graph<GraphLabel, NodeLabel, EdgeLabel>({multigraph: true});
  graph.setGraph({rankdir: "LR", marginx: 14, marginy: 14, ranksep: 40, nodesep: 14, edgesep: 12});
  const label = (key: GraphKey) => key.name.length > 25 ? key.name.slice(0, 24) + "…" : key.name;
  for (const edge of edges) {
    for (const key of [edge.from, edge.to]) {
      const id = keyIdentity(key);
      if (keys.has(id)) continue;
      keys.set(id, key);
      firstEdge.set(id, edge);
      graph.setNode(id, {width: Math.max(76, Math.max(label(key).length, key.scope.length) * 8 + 18), height: 42});
    }
  }
  edges.forEach((edge, index) => graph.setEdge(keyIdentity(edge.from), keyIdentity(edge.to), {}, String(index)));
  layout(graph);
  const graphWidth = graph.graph().width ?? 1;
  const graphHeight = graph.graph().height ?? 1;
  const paths = edges.map((edge, index) => ({
    edge, points: graph.edge(keyIdentity(edge.from), keyIdentity(edge.to), String(index)).points ?? [],
  }));
  let scale = 1;
  let panX = 0;
  let panY = 0;
  let displayScale = 1;
  let offsetX = 0;
  let offsetY = 0;
  let pointer: {x: number; y: number; moved: boolean} | null = null;

  function arrowPath(points: Point[]) {
    if (!context || points.length < 2) return;
    const [first, ...rest] = points;
    const tip = rest[rest.length - 1];
    const previous = points[points.length - 2];
    const distance = Math.hypot(tip.x - previous.x, tip.y - previous.y);
    context.beginPath();
    context.moveTo(first.x, first.y);
    for (const point of rest) context.lineTo(point.x, point.y);
    if (distance > 0) {
      const ux = (tip.x - previous.x) / distance;
      const uy = (tip.y - previous.y) / distance;
      context.lineTo(tip.x - 7 * ux + 4 * uy, tip.y - 7 * uy - 4 * ux);
      context.moveTo(tip.x, tip.y);
      context.lineTo(tip.x - 7 * ux - 4 * uy, tip.y - 7 * uy + 4 * ux);
    }
    context.stroke();
  }

  function draw() {
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (!context || !width || !height) return;
    const ratio = window.devicePixelRatio || 1;
    canvas.width = width * ratio;
    canvas.height = height * ratio;
    const fit = Math.min(1, width / graphWidth, height / graphHeight);
    displayScale = Math.max(.35, fit) * scale;
    offsetX = Math.max(0, (width - graphWidth * fit) / 2) + panX;
    offsetY = Math.max(0, (height - graphHeight * fit) / 2) + panY;
    context.setTransform(ratio, 0, 0, ratio, offsetX * ratio, offsetY * ratio);
    context.scale(displayScale, displayScale);
    const tones = getComputedStyle(document.documentElement);
    const blue = tones.getPropertyValue("--blue").trim();
    const ink = tones.getPropertyValue("--ink").trim();
    const muted = tones.getPropertyValue("--muted").trim();
    const surface = tones.getPropertyValue("--surface").trim();
    context.strokeStyle = blue;
    context.lineWidth = 1.3;
    for (const {edge, points} of paths) {
      const solid = edge.guard === "always" && edge.evidence !== "unknown" && edge.evidence !== "heuristic";
      context.globalAlpha = solid ? .66 : .45;
      context.setLineDash(solid ? [] : [5, 5]);
      arrowPath(points);
    }
    context.setLineDash([]);
    context.globalAlpha = 1;
    context.textAlign = "center";
    for (const [id, key] of keys) {
      const {x, y, width, height} = graph.node(id);
      if (x === undefined || y === undefined) continue;
      context.fillStyle = surface;
      context.fillRect(x - width / 2, y - height / 2, width, height);
      context.strokeRect(x - width / 2, y - height / 2, width, height);
      context.font = "12px Segoe UI, sans-serif";
      context.fillStyle = ink;
      context.fillText(label(key), x, y - 1);
      context.font = "10px Segoe UI, sans-serif";
      context.fillStyle = muted;
      context.fillText(key.scope, x, y + 13);
    }
  }

  function zoom(factor: number) {
    scale = Math.min(3, Math.max(.45, scale * factor));
    draw();
  }

  const listeners = new AbortController();
  const options = {signal: listeners.signal};
  canvas.addEventListener("pointerdown", (event) => {
    pointer = {x: event.clientX, y: event.clientY, moved: false};
    canvas.setPointerCapture(event.pointerId);
  }, options);
  canvas.addEventListener("pointermove", (event) => {
    if (!pointer) return;
    panX += event.clientX - pointer.x;
    panY += event.clientY - pointer.y;
    pointer = {x: event.clientX, y: event.clientY, moved: true};
    draw();
  }, options);
  canvas.addEventListener("pointerup", (event) => {
    const select = pointer && !pointer.moved;
    pointer = null;
    if (!select) return;
    const rect = canvas.getBoundingClientRect();
    const x = (event.clientX - rect.left - canvas.clientLeft - offsetX) / displayScale;
    const y = (event.clientY - rect.top - canvas.clientTop - offsetY) / displayScale;
    for (const [id, edge] of firstEdge) {
      const node = graph.node(id);
      if (node.x === undefined || node.y === undefined
        || Math.abs(x - node.x) > node.width / 2 || Math.abs(y - node.y) > node.height / 2) continue;
      onEdge(edge);
      break;
    }
  }, options);
  canvas.addEventListener("pointercancel", () => { pointer = null; }, options);
  canvas.addEventListener("keydown", (event) => {
    if (event.key === "+" || event.key === "=") zoom(1.2);
    if (event.key === "-") zoom(1 / 1.2);
  }, options);
  const resize = new ResizeObserver(draw);
  resize.observe(canvas);
  draw();
  return {zoom, dispose() {
    listeners.abort();
    resize.disconnect();
  }};
}
