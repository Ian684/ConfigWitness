import type {GraphEdge, GraphKey} from "./dependency-graph";

export const keyIdentity = (key: GraphKey) => JSON.stringify([key.scope, key.owner, key.name]);

export function drawGraph(canvas: HTMLCanvasElement, edges: readonly GraphEdge[], onEdge: (edge: GraphEdge) => void) {
  const context = canvas.getContext("2d");
  if (!context) return null;
  const keys = new Map<string, GraphKey>();
  const firstEdge = new Map<string, GraphEdge>();
  for (const edge of edges) {
    for (const key of [edge.from, edge.to]) {
      const id = keyIdentity(key);
      keys.set(id, key);
      if (!firstEdge.has(id)) firstEdge.set(id, edge);
    }
  }
  const scopes = [...new Set([...keys.values()].map((key) => key.scope))].sort();
  const positions = new Map<string, {x: number; y: number; key: GraphKey}>();
  let scale = 1;
  let panX = 0;
  let panY = 0;
  let pointer: {x: number; y: number; moved: boolean} | null = null;

  function draw() {
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (!context || !width || !height) return;
    const ratio = window.devicePixelRatio || 1;
    canvas.width = width * ratio;
    canvas.height = height * ratio;
    context.setTransform(ratio, 0, 0, ratio, panX * ratio, panY * ratio);
    context.scale(scale, scale);
    positions.clear();
    const tones = getComputedStyle(document.documentElement);
    const blue = tones.getPropertyValue("--blue").trim();
    const ink = tones.getPropertyValue("--ink").trim();
    const muted = tones.getPropertyValue("--muted").trim();
    scopes.forEach((scope, column) => {
      const list = [...keys].filter(([, key]) => key.scope === scope);
      list.forEach(([id, key], row) => positions.set(id, {
        x: (column + 0.5) * width / scopes.length,
        y: 28 + (row + 0.5) * Math.max(21, (height - 55) / list.length),
        key,
      }));
    });
    context.strokeStyle = blue;
    context.lineWidth = 1.3;
    for (const edge of edges) {
      const from = positions.get(keyIdentity(edge.from));
      const to = positions.get(keyIdentity(edge.to));
      if (!from || !to) continue;
      const distance = Math.hypot(to.x - from.x, to.y - from.y);
      if (distance < 1) continue;
      const ux = (to.x - from.x) / distance;
      const uy = (to.y - from.y) / distance;
      const x = to.x - 8 * ux;
      const y = to.y - 8 * uy;
      const solid = edge.guard === "always" && edge.evidence !== "unknown" && edge.evidence !== "heuristic";
      context.globalAlpha = solid ? .66 : .45;
      context.setLineDash(solid ? [] : [5, 5]);
      context.beginPath();
      context.moveTo(from.x + 6 * ux, from.y + 6 * uy);
      context.lineTo(x, y);
      context.lineTo(x - 6 * ux + 4 * uy, y - 6 * uy - 4 * ux);
      context.moveTo(x, y);
      context.lineTo(x - 6 * ux - 4 * uy, y - 6 * uy + 4 * ux);
      context.stroke();
    }
    context.setLineDash([]);
    context.globalAlpha = 1;
    context.font = "12px Segoe UI, sans-serif";
    context.textAlign = "center";
    for (const {x, y, key} of positions.values()) {
      context.fillStyle = blue;
      context.beginPath();
      context.arc(x, y, 4, 0, Math.PI * 2);
      context.fill();
      context.fillStyle = ink;
      context.fillText(key.name.slice(0, 30), x, y + 17);
    }
    context.fillStyle = muted;
    scopes.forEach((scope, column) => context.fillText(scope, (column + .5) * width / scopes.length, 20));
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
    const x = (event.clientX - rect.left - panX) / scale;
    const y = (event.clientY - rect.top - panY) / scale;
    for (const [id, point] of positions) {
      if (Math.hypot(x - point.x, y - point.y) >= 13) continue;
      const edge = firstEdge.get(id);
      if (edge) onEdge(edge);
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
