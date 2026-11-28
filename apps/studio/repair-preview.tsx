import {useRef} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {type GraphEdge, type GraphKey, keyLabel} from "./dependency-graph";
import {keyIdentity} from "./graph-canvas";
import type {DiffFinding} from "./semantic-diff";

interface Candidate {
  id: string;
  patch: string;
  path: string;
  key: GraphKey;
  cost: {files: number; keys: number; weight: number};
  after_analysis_id: string;
  impact: {nodes: readonly {key: GraphKey; via: GraphEdge}[]};
  new_findings: readonly DiffFinding[];
}

interface RepairReport {
  rule_id: string;
  status: "verified" | "already_satisfied" | "inconclusive" | "no_safe_candidate";
  considered: number;
  rejected_protected: number;
  incomplete: boolean;
  candidates: readonly Candidate[];
}

interface RepairProps {
  language: string;
  initialRule: string;
  report: RepairReport | null;
  allowApply: boolean;
  onPreview: (rule: string, path: string) => void;
  onApply: (rule: string, candidate: Candidate) => void;
  onEdge: (edge: GraphEdge) => void;
  onFinding: (finding: DiffFinding) => void;
}

function RepairPreview({language, initialRule, report, allowApply, onPreview, onApply, onEdge, onFinding}: RepairProps) {
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const rule = useRef<HTMLInputElement>(null);
  const path = useRef<HTMLInputElement>(null);
  const details = (rows: [string, string][]) => <dl>
    {rows.flatMap(([caption, value]) => [<dt key={caption + "-label"}>{caption}</dt>, <dd key={caption}>{value}</dd>])}
  </dl>;

  return <>
    <form className="filters" onSubmit={(event) => {
      event.preventDefault();
      onPreview(rule.current?.value ?? "", path.current?.value ?? "");
    }}>
      <input ref={rule} defaultValue={initialRule} aria-label={tr("Finding or rule identifier", "診斷或規則識別碼")}
        placeholder={tr("Finding or rule identifier", "診斷或規則識別碼")} />
      <input ref={path} defaultValue=".env.example" aria-label={tr("Allowed file", "允許修改的檔案")}
        placeholder={tr("Allowed file", "允許修改的檔案")} />
      <button className="primary" type="submit">{tr("Preview", "預覽")}</button>
    </form>
    {report && <>
      <section className="card">
        <h2>{tr("Verification", "驗證結果")}</h2>
        <dl>
          <dt>{tr("Status", "狀態")}</dt>
          <dd><span className={"state " + report.status}>{report.status.replaceAll("_", " ")}</span></dd>
          <dt>{tr("Rule", "規則")}</dt><dd>{report.rule_id}</dd>
          <dt>{tr("Considered", "已檢查的候選")}</dt><dd>{String(report.considered)}</dd>
          <dt>{tr("Rejected by protection", "因保護條件而排除")}</dt><dd>{String(report.rejected_protected)}</dd>
        </dl>
        {report.incomplete && <p className="muted">{tr("Some candidates could not be evaluated within the analysis limits.",
          "部分候選修復無法在分析上限內完成驗證。")}</p>}
      </section>
      {report.candidates.map((candidate) => <section className="card" key={candidate.id}>
        <h2>{candidate.path}</h2>
        {details([
          [tr("Setting", "設定"), keyLabel(candidate.key)],
          [tr("Files changed", "變更檔案"), String(candidate.cost.files)],
          [tr("Keys changed", "變更設定鍵"), String(candidate.cost.keys)],
          [tr("Weight", "權重"), String(candidate.cost.weight)],
          [tr("After analysis", "修復後分析"), candidate.after_analysis_id],
        ])}
        <pre>{candidate.patch}</pre>
        {candidate.impact.nodes.length > 0 && <>
          <h3>{tr("Downstream settings", "下游設定")}</h3>
          <ul>{candidate.impact.nodes.map(({key, via}) => <li key={keyIdentity(key)}>
            <button type="button" onClick={() => onEdge(via)}>{keyLabel(key)}</button>
          </li>)}</ul>
        </>}
        {candidate.new_findings.length > 0 && <>
          <h3>{tr("New findings", "新增診斷")}</h3>
          <ul>{candidate.new_findings.map((finding) => <li key={finding.fingerprint}>
            <button type="button" onClick={() => onFinding(finding)}>{finding.rule} · {finding.rule_id}</button>
          </li>)}</ul>
        </>}
        {allowApply && <button type="button" onClick={() => onApply(report.rule_id, candidate)}>
          {tr("Apply verified candidate", "套用已驗證候選")}
        </button>}
      </section>)}
    </>}
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderRepairPreview(props: RepairProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<RepairPreview {...props} />));
  return panel;
}

export function clearRepairPreview() {
  root?.unmount();
  root = undefined;
}
