import type {ReactNode} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {type GraphEdge, type GraphKey, keyLabel} from "./dependency-graph";
import {keyIdentity} from "./graph-canvas";
import type {DiffFinding, KeyChange} from "./semantic-diff";
import {stringifyWireJson} from "./wire-json";

interface Span {path: string; line: number; column: number}
interface Resolved {state: string; value?: {value: unknown}}
interface Candidate {definition: {source: Span; precedence_rule: string; value: Resolved}; status: string}
interface Setting {key: GraphKey; value: Resolved; candidates: readonly Candidate[]}
interface FileSummary {path: string; kind: string; observed_items: number}
interface Issue {kind: string; path: string | null}

export type Evidence =
  | {kind: "finding"; finding: DiffFinding; onKey: ((key: GraphKey) => void) | null}
  | {kind: "edge"; edge: GraphEdge}
  | {kind: "setting"; setting: Setting}
  | {kind: "file"; file: FileSummary; values: readonly Setting[]; issues: readonly Issue[]}
  | {kind: "diff"; change: KeyChange; onEdge: (edge: GraphEdge) => void};

type Translate = (en: string, zh: string) => string;
const source = (span: {path: string; line: number} | undefined) => span ? span.path + ":" + span.line : "—";
const valueText = (value: Resolved) => value.state === "known" ? stringifyWireJson(value.value?.value) : value.state;

function Summary({rows}: {rows: readonly [string, ReactNode][]}) {
  return <dl>{rows.flatMap(([label, content]) => [<dt key={label + "-label"}>{label}</dt>, <dd key={label}>{content}</dd>])}</dl>;
}

function Badge({state}: {state: string}) {
  return <span className={"state " + state}>{state.replaceAll("_", " ")}</span>;
}

function FileEvidence({record, tr}: {record: Extract<Evidence, {kind: "file"}>; tr: Translate}) {
  const {file, values, issues} = record;
  const definitions = values.flatMap(({key, candidates}) => candidates
    .filter(({definition}) => definition.source.path === file.path)
    .map((candidate) => ({key, ...candidate})));
  definitions.sort((left, right) => left.definition.source.line - right.definition.source.line
    || left.definition.source.column - right.definition.source.column);
  return <>
    <Summary rows={[[tr("File type", "檔案類型"), file.kind], [tr("Observed items", "觀察項目"), file.observed_items]]} />
    <h3>{tr("Setting evidence", "設定來源證據")}</h3>
    {definitions.length ? <div className="scroll"><table>
      <thead><tr>{[tr("Location", "位置"), tr("Setting", "設定"), tr("State", "狀態"), tr("Value", "值")]
        .map((label) => <th key={label} scope="col">{label}</th>)}</tr></thead>
      <tbody>{definitions.slice(0, 80).map(({key, definition, status}, index) => <tr key={index}>
        <td>{source(definition.source)}:{definition.source.column}</td>
        <td>{keyLabel(key)}</td><td><Badge state={status} /></td><td>{valueText(definition.value)}</td>
      </tr>)}</tbody>
    </table></div> : <p className="muted">{tr("No scoped settings were extracted from this file.", "這個檔案沒有提取出具作用域的設定。")}</p>}
    {definitions.length > 80 && <p className="muted">{tr("Showing the first 80 definitions.", "顯示前 80 筆設定定義。")}</p>}
    {issues.filter((issue) => issue.path === file.path).map(({kind}, index) => <p key={index}><Badge state={kind} /></p>)}
  </>;
}

function InspectorBody({record, tr}: {record: Evidence; tr: Translate}) {
  switch (record.kind) {
    case "file":
      return <FileEvidence record={record} tr={tr} />;
    case "setting":
      return <>
        <Summary rows={[[tr("Value", "值"), valueText(record.setting.value)], [tr("State", "狀態"), <Badge state={record.setting.value.state} />]]} />
        <h3>{tr("Candidate sources", "候選來源")}</h3>
        {record.setting.candidates.map(({definition, status}, index) => <p key={index}>
          <code>{source(definition.source)}</code><br />
          {status} · {definition.precedence_rule}<br /><code>{valueText(definition.value)}</code>
        </p>)}
      </>;
    case "edge":
      return <Summary rows={[
        [tr("From", "起點"), keyLabel(record.edge.from)], [tr("To", "終點"), keyLabel(record.edge.to)],
        [tr("Kind", "種類"), record.edge.kind], [tr("Guard", "條件"), record.edge.guard],
        [tr("Evidence", "證據"), record.edge.evidence], [tr("Source", "來源"), source(record.edge.source)],
      ]} />;
    case "finding":
      return <>
        <p>{record.finding.message}</p>
        <Summary rows={[[tr("Status", "狀態"), <Badge state={record.finding.status} />],
          [tr("Severity", "嚴重度"), record.finding.severity], [tr("Rule", "規則"), record.finding.rule_id]]} />
        <h3>{tr("Evidence", "證據")}</h3>
        {record.finding.sources.map((item, index) => <p key={index}><code>{source(item)}</code></p>)}
        {record.finding.keys.map((key) => record.onKey
          ? <button type="button" key={keyIdentity(key)} onClick={() => record.onKey?.(key)}>{keyLabel(key)}</button>
          : <p key={keyIdentity(key)}><code>{keyLabel(key)}</code></p>)}
      </>;
    case "diff":
      return <>
        <Summary rows={[
          [tr("Effective", "有效值"), record.change.effective], [tr("Definitions", "設定定義"), String(record.change.definitions_changed)],
          [tr("Provenance", "來源"), String(record.change.provenance_changed)], [tr("Links", "依賴關係"), String(record.change.links_changed)],
        ]} />
        {([
          [tr("Base downstream", "基準提交的下游"), record.change.base_impact],
          [tr("Head downstream", "目標提交的下游"), record.change.head_impact],
        ] as const).map(([title, slice]) => slice?.nodes.length ? <section key={title}>
          <h3>{title}</h3>
          {slice.nodes.map(({key, via}) => <button type="button" key={keyIdentity(key)} onClick={() => record.onEdge(via)}>{keyLabel(key)}</button>)}
        </section> : null)}
      </>;
  }
}

function inspectorTitle(record: Evidence, tr: Translate) {
  switch (record.kind) {
    case "file": return record.file.path;
    case "setting": return keyLabel(record.setting.key);
    case "edge": return tr("Dependency evidence", "依賴證據");
    case "finding": return record.finding.rule;
    case "diff": return keyLabel(record.change.key);
  }
}

let root: Root | undefined;

export function renderEvidenceInspector(container: HTMLElement, record: Evidence, language: string, close: () => void) {
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const mounted = root ??= createRoot(container);
  flushSync(() => mounted.render(<>
    <h2 id="inspector-title">{inspectorTitle(record, tr)}</h2>
    <InspectorBody record={record} tr={tr} />
    <button type="button" className="secondary" onClick={close}>{tr("Close", "關閉")}</button>
  </>));
  container.hidden = false;
}

export function clearEvidenceInspector(container: HTMLElement) {
  container.hidden = true;
  root?.unmount();
  root = undefined;
}
