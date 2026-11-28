import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {type GraphEdge, keyLabel} from "./dependency-graph";
import type {DiffFinding} from "./semantic-diff";

type Metric = readonly [caption: string, count: number, target: string];

interface OverviewProps {
  entries: readonly Metric[];
  language: string;
  findings: readonly DiffFinding[];
  edges: readonly GraphEdge[];
  onNavigate: (target: string) => void;
  onFinding: (finding: DiffFinding) => void;
  onEdge: (edge: GraphEdge) => void;
}

function Overview({entries, language, findings, edges, onNavigate, onFinding, onEdge}: OverviewProps) {
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  return <>
    <div className="grid">
      {entries.map(([caption, count, target]) => <button key={caption} className="metric" type="button" onClick={() => onNavigate(target)}>
        <span>{caption}</span><strong>{count}</strong>
      </button>)}
    </div>
    <div className="columns">
      <section className="card">
        <h2>{tr("Recent findings", "這次分析的診斷")}</h2>
        {findings.length ? <div className="scroll"><table>
          <thead><tr>{[tr("Rule", "規則"), tr("Status", "狀態"), tr("Severity", "嚴重度"), tr("Source", "來源")]
            .map((name) => <th key={name} scope="col">{name}</th>)}</tr></thead>
          <tbody>{findings.slice(0, 8).map((finding) => {
            const source = finding.sources[0];
            return <tr key={finding.fingerprint}>
              <td><button type="button" onClick={() => onFinding(finding)}>{finding.rule} · {finding.rule_id}</button></td>
              <td><span className={"state " + finding.status}>{finding.status.replaceAll("_", " ")}</span></td>
              <td>{finding.severity}</td><td>{source ? source.path + ":" + source.line : "—"}</td>
            </tr>;
          })}</tbody>
        </table></div> : <p className="empty">{tr("No findings in this scan.", "本次掃描沒有診斷。")}</p>}
      </section>
      <section className="card">
        <h2>{tr("Configuration links", "設定依賴")}</h2>
        {edges.length ? <div className="scroll"><table>
          <thead><tr>{[tr("From", "起點"), tr("To", "終點"), tr("Kind", "種類")]
            .map((name) => <th key={name} scope="col">{name}</th>)}</tr></thead>
          <tbody>{edges.slice(0, 5).map((edge, index) => <tr key={index}>
            <td><button type="button" onClick={() => onEdge(edge)}>{keyLabel(edge.from)}</button></td>
            <td>{keyLabel(edge.to)}</td><td>{edge.kind}</td>
          </tr>)}</tbody>
        </table></div> : <p className="empty">{tr("No supported edges.", "沒有可建立的依賴邊。")}</p>}
        <button type="button" onClick={() => onNavigate("graph")}>{tr("Open graph", "開啟依賴圖")}</button>
      </section>
    </div>
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderOverview(props: OverviewProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<Overview {...props} />));
  return panel;
}

export function clearOverview() {
  root?.unmount();
  root = undefined;
}
