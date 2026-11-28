import {useRef} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {type GraphKey, keyLabel} from "./dependency-graph";
import {keyIdentity} from "./graph-canvas";
import {stringifyWireJson} from "./wire-json";

interface Assignment {
  key: GraphKey;
  value: {state: string; value?: {value: unknown}};
}

interface SearchReport {
  queries: readonly {
    rule_id: string;
    status: "sat" | "unsat" | "unknown";
    reason: string | null;
    complete: boolean;
    feasible: boolean;
    visited_nodes: number;
    optimal: boolean;
    witnesses: readonly {
      cost: number | bigint;
      assignment: readonly Assignment[];
      delta: readonly Assignment[];
    }[];
  }[];
}

interface CounterexampleProps {
  language: string;
  target: string;
  initialRule: string;
  domain: string;
  hasDefaultDomain: boolean;
  report: SearchReport | null;
  onDomain: (text: string) => void;
  onLoadDemo: () => Promise<string | undefined>;
  onSearch: (rule: string, maxResults: number, seconds: number, domain: string) => void;
  onExport: () => void;
}

function CounterexampleLab(props: CounterexampleProps) {
  const {language, target, initialRule, hasDefaultDomain, report, onDomain, onLoadDemo, onSearch, onExport} = props;
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const rule = useRef<HTMLInputElement>(null);
  const max = useRef<HTMLInputElement>(null);
  const timeout = useRef<HTMLInputElement>(null);
  const domain = useRef<HTMLTextAreaElement>(null);
  const caption = tr("Finite domain JSON", "有限域 JSON");
  return <>
    <form className="filters" onSubmit={(event) => {
      event.preventDefault();
      onSearch(rule.current?.value ?? "", Number(max.current?.value), Number(timeout.current?.value), domain.current?.value.trim() ?? "");
    }}>
      <input ref={rule} defaultValue={initialRule} aria-label={tr("Rule identifier (optional)", "規則識別碼（選填）")}
        placeholder={tr("Rule identifier (optional)", "規則識別碼（選填）")} />
      <label className="control">{tr("Results", "筆數")}
        <input ref={max} type="number" defaultValue="1" min="1" max="10" required
          aria-label={tr("Maximum results", "最多反例數")} />
      </label>
      <label className="control">{tr("Seconds", "秒數")}
        <input ref={timeout} type="number" defaultValue="3" min="1" max="15" required
          aria-label={tr("Time limit (seconds)", "時間上限（秒）")} />
      </label>
      <button type="submit" className="primary">{tr("Search finite domain", "搜尋有限域")}</button>
    </form>
    <section className="card">
      <h2>{tr("Finite domain", "有限域")}</h2>
      <details open={Boolean(props.domain.trim()) || !hasDefaultDomain}>
        <summary>{tr("Edit finite domain", "編輯有限域")}</summary>
        <label className="draft-field">{caption}
          <textarea ref={domain} defaultValue={props.domain} rows={8} spellCheck={false} aria-label={caption}
            onInput={(event) => onDomain(event.currentTarget.value)} />
        </label>
        {hasDefaultDomain && <p className="muted">{tr("Leave blank to use the configured domain.", "保留空白時使用已指定的有限域。")}</p>}
        {target === "demo" && <button type="button" onClick={async () => {
          const text = await onLoadDemo();
          if (text === undefined) return;
          if (domain.current) domain.current.value = text;
          onDomain(text);
        }}>{tr("Load demo domain", "載入範例有限域")}</button>}
      </details>
    </section>
    {report && <section className="card">
      <h2>{tr("Search result", "搜尋結果")}</h2>
      <button type="button" onClick={onExport}>{tr("Export witness", "匯出反例")}</button>
      {report.queries.map((query) => <section key={query.rule_id}>
        <h3>{query.rule_id}</h3>
        <dl>
          <dt>{tr("Status", "狀態")}</dt><dd><span className={"state " + query.status}>{query.status}</span></dd>
          <dt>{tr("Nodes", "搜尋節點")}</dt><dd>{String(query.visited_nodes)}</dd>
          <dt>{tr("Optimal", "最佳解")}</dt><dd>{String(query.optimal)}</dd>
          <dt>{tr("Complete", "搜尋完成")}</dt><dd>{String(query.complete)}</dd>
          <dt>{tr("Feasible inputs", "存在可行輸入")}</dt><dd>{String(query.feasible)}</dd>
          <dt>{tr("Reason", "原因")}</dt><dd>{query.reason ?? "—"}</dd>
        </dl>
        {query.witnesses.map((witness) => <section className="card" key={stringifyWireJson(witness.assignment)}>
          <h4>{tr("Verified assignment", "已驗證的設定組合")}</h4>
          <p>{tr("Cost", "成本")} · {String(witness.cost)}</p>
          <div className="scroll"><table>
            <thead><tr><th scope="col">{tr("Key", "設定鍵")}</th><th scope="col">{tr("Value", "值")}</th></tr></thead>
            <tbody>{witness.assignment.map(({key, value}) => <tr key={keyIdentity(key)}>
              <td>{keyLabel(key)}</td>
              <td>{value.state === "known" ? stringifyWireJson(value.value?.value) : value.state}</td>
            </tr>)}</tbody>
          </table></div>
          <h4>{tr("Changes from baseline", "相對於基準的變更")}</h4>
          <pre>{stringifyWireJson(witness.delta, 2)}</pre>
        </section>)}
      </section>)}
    </section>}
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderCounterexampleLab(props: CounterexampleProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<CounterexampleLab key={props.target} {...props} />));
  return panel;
}

export function clearCounterexampleLab() {
  root?.unmount();
  root = undefined;
}
