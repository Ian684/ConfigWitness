import {useRef} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {type GraphEdge, type GraphKey, keyLabel} from "./dependency-graph";
import {keyIdentity} from "./graph-canvas";
import {stringifyWireJson} from "./wire-json";

type Value = {state: string; value?: {value: unknown}} | null;

interface Impact {
  nodes: readonly {key: GraphKey; via: GraphEdge}[];
}

export interface KeyChange {
  key: GraphKey;
  effective: "unchanged" | "changed" | "inconclusive";
  definitions_changed: boolean;
  provenance_changed: boolean;
  links_changed: boolean;
  base_value: Value;
  head_value: Value;
  base_impact: Impact | null;
  head_impact: Impact | null;
}

export interface DiffFinding {
  fingerprint: string;
  rule: string;
  rule_id: string;
  message: string;
  status: string;
  severity: string;
  sources: readonly {path: string; line: number}[];
  keys: readonly GraphKey[];
}

interface Report {
  scenario_id: string;
  base_revision: string;
  head_revision: string;
  impact_truncated: boolean;
  unsupported_syntax_paths: number;
  keys: readonly KeyChange[];
  syntax: readonly {status: string; path: string; previous_path: string | null}[];
  findings: readonly {
    transition: "new" | "fixed" | "persistent" | "coverage_inconclusive";
    base: DiffFinding | null;
    head: DiffFinding | null;
  }[];
}

interface DiffProps {
  language: string;
  report: Report | null;
  onCompare: (base: string, head: string) => void;
  onChange: (change: KeyChange) => void;
  onFinding: (finding: DiffFinding) => void;
}

function valueText(value: Value) {
  if (value?.state === "known") return stringifyWireJson(value.value?.value);
  return value?.state ?? "—";
}

function SemanticDiff({language, report, onCompare, onChange, onFinding}: DiffProps) {
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const base = useRef<HTMLInputElement>(null);
  const head = useRef<HTMLInputElement>(null);
  const columns = (labels: string[]) => <thead><tr>{labels.map((name) => <th key={name} scope="col">{name}</th>)}</tr></thead>;

  return <>
    <form className="filters" onSubmit={(event) => {
      event.preventDefault();
      onCompare(base.current?.value ?? "", head.current?.value ?? "");
    }}>
      <input ref={base} aria-label={tr("Base revision", "基準提交")} placeholder={tr("Base revision", "基準提交")} defaultValue="HEAD~1" />
      <input ref={head} aria-label={tr("Head revision", "目標提交")} placeholder={tr("Head revision", "目標提交")} defaultValue="HEAD" />
      <button className="primary" type="submit">{tr("Compare", "比較")}</button>
    </form>
    {report && <>
      <p className="muted">{tr("Scenario", "情境")} · {report.scenario_id} · <code title={report.base_revision}>{report.base_revision.slice(0, 12)}</code>
        {" → "}<code title={report.head_revision}>{report.head_revision.slice(0, 12)}</code></p>
      <section className="card">
        <h2>{tr("Effective changes", "有效設定差異")}</h2>
        {report.keys.length ? <div className="scroll"><table>
          {columns([tr("Key", "設定鍵"), tr("Change", "變動"), tr("Before", "比較前"), tr("After", "比較後")])}
          <tbody>{report.keys.slice(0, 300).map((change) => <tr key={keyIdentity(change.key)}>
            <td><button type="button" onClick={() => onChange(change)}>{keyLabel(change.key)}</button></td>
            <td><span className={"state " + change.effective}>{change.effective}</span></td>
            <td>{valueText(change.base_value)}</td><td>{valueText(change.head_value)}</td>
          </tr>)}</tbody>
        </table></div> : <p className="empty">{tr("No effective or evidence changes in this subset.", "這個分析範圍內沒有有效設定或證據變動。")}</p>}
        {report.impact_truncated && <p className="muted">{tr("Some downstream paths exceeded the analysis limit.", "部分下游路徑超出分析上限。")}</p>}
      </section>
      <section className="card">
        <h2>{tr("Finding changes", "診斷變動")}</h2>
        {report.findings.length ? <div className="scroll"><table>
          {columns([tr("Rule", "規則"), tr("Change", "變動"), tr("Source", "來源")])}
          <tbody>{report.findings.slice(0, 300).map(({transition, base, head}) => {
            const finding = head ?? base;
            if (!finding) return null;
            const source = finding.sources[0];
            const captions = {new: tr("New", "新增"), fixed: tr("Fixed", "已修復"), persistent: tr("Persistent", "持續存在"),
              coverage_inconclusive: tr("Coverage inconclusive", "涵蓋範圍未定")};
            return <tr key={finding.fingerprint}>
              <td><button type="button" onClick={() => onFinding(finding)}>{finding.rule} · {finding.rule_id}</button></td>
              <td>{captions[transition]}</td>
              <td>{source ? source.path + ":" + source.line : "—"}</td>
            </tr>;
          })}</tbody>
        </table></div> : <p className="empty">{tr("No findings in either revision.", "兩個提交皆無診斷。")}</p>}
      </section>
      <section className="card">
        <h2>{tr("File changes", "檔案變動")}</h2>
        <div className="scroll"><table>
          {columns([tr("Status", "狀態"), tr("Previous path", "原路徑"), tr("Path", "路徑")])}
          <tbody>{report.syntax.slice(0, 300).map((item) => <tr key={item.path}>
            <td>{item.status}</td><td>{item.previous_path ?? "—"}</td><td>{item.path}</td>
          </tr>)}</tbody>
        </table></div>
        {report.unsupported_syntax_paths > 0 && <p className="muted">
          {tr("Unsupported file paths", "不支援的檔案路徑")} · {report.unsupported_syntax_paths}
        </p>}
      </section>
    </>}
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderSemanticDiff(props: DiffProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<SemanticDiff {...props} />));
  return panel;
}

export function clearSemanticDiff() {
  root?.unmount();
  root = undefined;
}
