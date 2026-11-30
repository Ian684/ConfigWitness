import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";

interface Finding {
  fingerprint: string;
  rule: string;
  rule_id: string;
  status: string;
  severity: string;
  sources: readonly {path: string; line: number}[];
  keys?: readonly {name: string}[];
}

interface FindingsProps {
  findings: readonly Finding[];
  filter: string;
  language: string;
  onFilter: (status: string) => void;
  onSelect: (finding: Finding) => void;
}

function FindingsPanel({findings, filter, language, onFilter, onSelect}: FindingsProps) {
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const statuses = [...new Set(findings.map((finding) => finding.status))];
  const visible = findings.filter((finding) => !filter || finding.status === filter);
  return <>
    <div className="filters">
      <select aria-label={tr("Finding status", "診斷狀態")} value={filter}
        onChange={(event) => onFilter(event.currentTarget.value)}>
        <option value="">{tr("All statuses", "所有狀態")}</option>
        {statuses.map((status) => <option key={status} value={status}>{status}</option>)}
      </select>
    </div>
    <section className="card">
      <h2>{tr("Findings", "診斷結果")}</h2>
      {visible.length ? <div className="scroll">
        <table>
          <thead><tr>
            {["Rule", "Status", "Severity", "Source"].map((name) => <th key={name} scope="col">{name}</th>)}
          </tr></thead>
          <tbody>{visible.map((finding) => {
            const first = finding.sources[0];
            return <tr key={finding.fingerprint}>
              <td><button type="button" aria-controls="inspector" onClick={() => onSelect(finding)}>
                {finding.rule} · {finding.rule_id}{finding.keys?.length ? " · " + finding.keys.map((key) => key.name).join(", ") : ""}
              </button></td>
              <td><span className={"state " + finding.status}>{finding.status.replaceAll("_", " ")}</span></td>
              <td>{finding.severity}</td>
              <td>{first ? first.path + ":" + first.line : "—"}</td>
            </tr>;
          })}</tbody>
        </table>
      </div> : <p className="empty">{tr("No matching findings.", "沒有符合條件的診斷。")}</p>}
    </section>
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderFindingsPanel(props: FindingsProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<FindingsPanel {...props} />));
  return panel;
}

export function clearFindingsPanel() {
  root?.unmount();
  root = undefined;
}
