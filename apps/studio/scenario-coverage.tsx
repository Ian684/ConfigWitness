import {type ReactNode, useRef} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import type {DiffFinding} from "./semantic-diff";

type Translate = (en: string, zh: string) => string;

export interface ScenarioDraft {
  id: string;
  profiles: string[];
  compose_files: string[];
  env_files: string[];
  environment_ref: string | null;
  image_metadata_ref: string | null;
}

interface Issue {kind: string; path: string | null}
interface Comparison {base_scenario: string; head_scenario: string; declared_pairs: number; findings: readonly DiffFinding[]}
interface DraftResult {scenario_id: string; files: readonly unknown[]; findings: readonly DiffFinding[]; issues: readonly Issue[]}
interface Coverage {
  values: Record<string, number>;
  issues: readonly Issue[];
  observed_test_coverage: number | null;
  observations: {expected_combinations: number; findings: readonly DiffFinding[]} | null;
}

interface CoverageProps {
  language: string;
  coverage: Coverage;
  local: boolean;
  comparisonSupported: boolean;
  comparisonHead?: string;
  configuredComparison: Comparison | null;
  draft: ScenarioDraft | null;
  draftBase: ScenarioDraft | null;
  draftResult: DraftResult | null;
  draftComparison: Comparison | null;
  onProfiles: (profiles: string[]) => void;
  onConfiguredComparison: () => void;
  onCopy: () => void;
  onImport: (file: File | undefined, asBase: boolean) => void;
  onDraftChange: (next: Partial<ScenarioDraft>, fieldId: string) => void;
  onResetBase: () => void;
  onAnalyze: () => void;
  onCompare: () => void;
  onDownload: () => void;
  onDiscard: () => void;
  onFinding: (finding: DiffFinding) => void;
  onDrift: (finding: DiffFinding) => void;
}

const lines = (text: string, separator = "\n") => text.split(separator).map((value) => value.trim()).filter(Boolean);

function Rows({columns, rows}: {columns: readonly string[]; rows: readonly {id: string; cells: ReactNode[]}[]}) {
  return <div className="scroll"><table>
    <thead><tr>{columns.map((col) => <th key={col} scope="col">{col}</th>)}</tr></thead>
    <tbody>{rows.map(({id, cells}) => <tr key={id}>{cells.map((cell, index) => <td key={columns[index]}>{cell}</td>)}</tr>)}</tbody>
  </table></div>;
}

function Summary({entries}: {entries: readonly [string, string][]}) {
  return <dl>{entries.flatMap(([label, value]) => [<dt key={label + "-label"}>{label}</dt>, <dd key={label}>{value}</dd>])}</dl>;
}

function FindingRows({findings, onSelect}: {findings: readonly DiffFinding[]; onSelect: (finding: DiffFinding) => void}) {
  return <Rows columns={["Rule", "Status", "Severity", "Source"]} rows={findings.map((finding) => {
    const source = finding.sources[0];
    return {id: finding.fingerprint, cells: [
      <button type="button" onClick={() => onSelect(finding)}>{finding.rule} · {finding.rule_id}</button>,
      <span className={"state " + finding.status}>{finding.status.replaceAll("_", " ")}</span>, finding.severity,
      source ? source.path + ":" + source.line : "—",
    ]};
  })} />;
}

const issueRows = (issues: readonly Issue[]) => issues.map((issue, index) => ({id: String(index), cells: [issue.kind, issue.path || "—"]}));

function DraftInput({title, onSelect}: {title: string; onSelect: (file: File | undefined) => void}) {
  return <label className="draft-field">{title}
    <input type="file" aria-label={title} accept=".json,application/json" onChange={(event) => {
      const input = event.currentTarget;
      onSelect(input.files?.[0]);
      input.value = "";
    }} />
  </label>;
}

function DraftEditor({props, tr}: {props: CoverageProps; tr: Translate}) {
  const {draft, draftBase, draftResult, draftComparison, comparisonHead, onCopy, onImport, onDraftChange,
    onResetBase, onAnalyze, onCompare, onDownload, onDiscard, onDrift} = props;
  return <section className="card">
    <h2>{tr("Scenario draft", "情境草稿")}</h2>
    {!draft ? <div className="filters">
      <button type="button" onClick={onCopy}>{tr("Copy launch scenario", "複製啟動情境")}</button>
      <DraftInput title={tr("Import a scenario draft", "匯入情境草稿")} onSelect={(file) => onImport(file, false)} />
    </div> : <>
      <p className="muted">{tr(
        "Enter one profile or file per line. File paths are relative to the selected workspace. If metadata declares host settings, use the scenario ID recorded in that file.",
        "每行填寫一個 profile 或檔案。檔案路徑相對於選定的工作區。若中繼資料宣告主機設定，請使用該檔案中的情境識別碼。",
      )}</p>
      <div className="draft-fields">
        <label className="draft-field">{tr("Scenario ID", "情境識別碼")}
          <input id="draft-id" defaultValue={draft.id} aria-label={tr("Scenario ID", "情境識別碼")}
            onInput={(event) => onDraftChange({id: event.currentTarget.value.trim()}, event.currentTarget.id)} />
        </label>
        {([
          ["profiles", tr("Compose profiles", "Compose profiles")],
          ["compose_files", tr("Compose files", "Compose 檔案")],
          ["env_files", tr("Compose environment files", "Compose 環境變數檔案")],
        ] as const).map(([field, caption]) => <label className="draft-field" key={field}>{caption}
          <textarea id={"draft-" + field} aria-label={caption} rows={2} defaultValue={draft[field].join("\n")}
            onInput={(event) => onDraftChange({[field]: lines(event.currentTarget.value)}, event.currentTarget.id)} />
        </label>)}
        {([
          ["environment_ref", tr("Host and process metadata path", "主機與程序中繼資料路徑")],
          ["image_metadata_ref", tr("Image metadata path", "映像中繼資料路徑")],
        ] as const).map(([field, caption]) => <label className="draft-field" key={field}>{caption}
          <input id={"draft-" + field} aria-label={caption} defaultValue={draft[field] ?? ""}
            onInput={(event) => onDraftChange({[field]: event.currentTarget.value.trim() || null}, event.currentTarget.id)} />
        </label>)}
      </div>
      {comparisonHead && <div className="filters">
        <DraftInput title={tr("Import comparison base draft", "匯入比較用基準草稿")} onSelect={(file) => onImport(file, true)} />
        {draftBase && <>
          <p className="muted">{tr("Base draft loaded: ", "已載入基準草稿 ")}{draftBase.id}</p>
          <button type="button" onClick={onResetBase}>{tr("Use launch scenario as base", "改用啟動情境當基準")}</button>
        </>}
      </div>}
      <div className="filters">
        <button type="button" className="primary" onClick={onAnalyze}>{tr("Analyze draft", "分析草稿")}</button>
        {comparisonHead && <button type="button" onClick={onCompare}>
          {draftBase ? tr("Compare drafts", "比較兩份草稿") : tr("Compare draft with launch", "比較草稿與啟動情境")}
        </button>}
        <button type="button" onClick={onDownload}>{tr("Download draft", "下載草稿")}</button>
        <button type="button" onClick={onDiscard}>{tr("Discard draft", "捨棄草稿")}</button>
      </div>
      {draftResult && <section>
        <h3>{tr("Draft result", "草稿結果")}</h3>
        <Summary entries={[[tr("Scenario", "情境"), draftResult.scenario_id],
          [tr("Scanned files", "已掃描檔案"), String(draftResult.files.length)],
          [tr("Findings", "診斷"), String(draftResult.findings.length)]]} />
        {draftResult.issues.length > 0 && <Rows columns={[tr("Coverage gap", "涵蓋缺口"), tr("Path", "路徑")]}
          rows={issueRows(draftResult.issues.slice(0, 40))} />}
      </section>}
      {draftComparison && <section id="draft-comparison">
        <h3>{tr("Draft drift", "草稿差異")}</h3>
        <Summary entries={[[tr("Base", "基準"), draftComparison.base_scenario], [tr("Head", "目標"), draftComparison.head_scenario],
          [tr("Declared pairs", "已宣告的比較項目"), String(draftComparison.declared_pairs)]]} />
        {draftComparison.findings.length ? <FindingRows findings={draftComparison.findings} onSelect={onDrift} />
          : <p className="empty">{tr("No drift findings for these pairs.", "這些比較項目沒有回報差異。")}</p>}
      </section>}
    </>}
  </section>;
}

function ScenarioCoverage(props: CoverageProps) {
  const {language, coverage, local, comparisonSupported, configuredComparison, onProfiles, onConfiguredComparison, onFinding, onDrift} = props;
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const profiles = useRef<HTMLInputElement>(null);
  const profileLabel = tr("Comma-separated Compose profiles", "Compose profiles（以逗號分隔）");
  return <>
    <section className="card">
      <h2>{tr("Observed setting states", "已觀察的設定狀態")}</h2>
      <Rows columns={[tr("State", "狀態"), tr("Count", "數量")]}
        rows={Object.entries(coverage.values).map(([state, count]) => ({id: state, cells: [
          <span className={"state " + state}>{state.replaceAll("_", " ")}</span>, count,
        ]}))} />
    </section>
    <section className="card">
      <h2>{tr("Coverage gaps", "涵蓋缺口")}</h2>
      {coverage.issues.length ? <Rows columns={[tr("Kind", "種類"), tr("Path", "路徑")]} rows={issueRows(coverage.issues)} />
        : <p className="muted">{tr("No gaps reported in this subset.", "這個分析範圍內沒有回報缺口。")}</p>}
      {coverage.observed_test_coverage === null || coverage.observations === null
        ? <p className="muted">{tr("Observed test coverage is unknown.", "目前沒有測試涵蓋率的觀察資料。")}</p>
        : <Summary entries={[
          [tr("Executed combinations", "已執行組合"), String(coverage.observed_test_coverage)],
          [tr("Expected combinations", "預期組合"), String(coverage.observations.expected_combinations)],
        ]} />}
    </section>
    {coverage.observations && coverage.observations.findings.length > 0 && <section className="card">
      <h2>{tr("Coverage findings", "涵蓋範圍診斷")}</h2>
      <FindingRows findings={coverage.observations.findings} onSelect={onFinding} />
    </section>}
    {local && <>
      <section className="card">
        <h2>{tr("Compose profile selection", "Compose profile 選擇")}</h2>
        <form className="filters" onSubmit={(event) => {
          event.preventDefault();
          onProfiles(lines(profiles.current?.value ?? "", ","));
        }}>
          <input ref={profiles} aria-label={profileLabel} placeholder={profileLabel} />
          <button type="submit">{tr("Analyze with these profiles", "以這些 profiles 分析")}</button>
        </form>
      </section>
      <DraftEditor props={props} tr={tr} />
    </>}
    {comparisonSupported && <section className="card">
      <h2>{tr("Scenario drift", "情境差異")}</h2>
      <button type="button" onClick={onConfiguredComparison}>{tr("Compare configured scenarios", "比較指定的情境")}</button>
      {configuredComparison && <>
        <Summary entries={[[tr("Base", "基準"), configuredComparison.base_scenario], [tr("Head", "目標"), configuredComparison.head_scenario]]} />
        <FindingRows findings={configuredComparison.findings} onSelect={onDrift} />
      </>}
    </section>}
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderScenarioCoverage(props: CoverageProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<ScenarioCoverage {...props} />));
  return panel;
}

export function clearScenarioCoverage() {
  root?.unmount();
  root = undefined;
}
