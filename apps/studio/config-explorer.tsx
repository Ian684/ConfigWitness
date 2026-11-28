import {useMemo} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";
import {stringifyWireJson} from "./wire-json";

interface SourceFile {
  path: string;
  kind: string;
  observed_items: number;
}

interface Setting {
  key: {scope: string; owner: string; name: string};
  value: {state: string; value?: {value: unknown}};
  candidates: readonly {definition: {source: {path: string; line: number}}}[];
}

interface ExplorerProps {
  values: readonly Setting[];
  files: readonly SourceFile[];
  language: string;
  query: string;
  scope: string;
  valueState: string;
  filePath: string;
  onScope: (scope: string) => void;
  onValueState: (state: string) => void;
  onFile: (file: SourceFile) => void;
  onClearFile: () => void;
  onSetting: (setting: Setting) => void;
}

interface Directory {
  folders: Map<string, Directory>;
  files: {name: string; file: SourceFile}[];
}

function directory(): Directory {
  return {folders: new Map(), files: []};
}

function sourceTree(files: readonly SourceFile[]): Directory {
  const tree = directory();
  for (const file of files) {
    const parts = file.path.split("/");
    const name = parts.pop() ?? file.path;
    let parent = tree;
    for (const folder of parts) {
      let child = parent.folders.get(folder);
      if (!child) {
        child = directory();
        parent.folders.set(folder, child);
      }
      parent = child;
    }
    parent.files.push({name, file});
  }
  return tree;
}

function SourceBranch({node, path, selected, onFile}: {
  node: Directory; path: string; selected: string; onFile: ExplorerProps["onFile"];
}) {
  return <ul className="file-tree">
    {node.files.map(({name, file}) => <li key={file.path}>
      <button type="button" aria-pressed={selected === file.path} onClick={() => onFile(file)}>{name}</button>
    </li>)}
    {[...node.folders].map(([name, child]) => {
      const folder = path + name + "/";
      return <li key={folder}><details open={selected.startsWith(folder)}>
        <summary>{name}</summary>
        <SourceBranch node={child} path={folder} selected={selected} onFile={onFile} />
      </details></li>;
    })}
  </ul>;
}

function ConfigExplorer(props: ExplorerProps) {
  const {values, files, scope, valueState, filePath, onScope, onValueState, onFile, onClearFile, onSetting} = props;
  const tr = (en: string, zh: string) => props.language === "zh" ? zh : en;
  const scopes = [...new Set(values.map(({key}) => key.scope))].sort();
  const states = [...new Set(values.map(({value}) => value.state))].sort();
  const tree = useMemo(() => sourceTree(files), [files]);
  const query = props.query.toLowerCase().trim();
  const filtered = values.filter(({key, value, candidates}) => {
    if ((scope && key.scope !== scope) || (valueState && value.state !== valueState)) return false;
    if (!filePath && !query) return true;
    const paths = candidates.map(({definition}) => definition.source.path);
    return (!filePath || paths.includes(filePath))
      && (!query || [key.scope + ":" + key.owner + " " + key.name, ...paths].join(" ").toLowerCase().includes(query));
  });
  return <>
    <div className="filters">
      <select id="config-scope" aria-label={tr("Scope", "範圍")} value={scope}
        onChange={(event) => onScope(event.currentTarget.value)}>
        <option value="">{tr("All scopes", "所有範圍")}</option>
        {scopes.map((name) => <option key={name} value={name}>{name}</option>)}
      </select>
      <select id="config-value-state" aria-label={tr("Value state", "設定狀態")} value={valueState}
        onChange={(event) => onValueState(event.currentTarget.value)}>
        <option value="">{tr("All value states", "所有設定狀態")}</option>
        {states.map((name) => <option key={name} value={name}>{name}</option>)}
      </select>
      {filePath && <button type="button" onClick={onClearFile}>{tr("Clear file filter", "清除檔案篩選")}</button>}
    </div>
    <details key={filePath} id="source-files" className="card" open={Boolean(filePath)}>
      <summary>{tr("Source files", "來源檔案")}</summary>
      {files.length ? <SourceBranch node={tree} path="" selected={filePath} onFile={onFile} />
        : <p className="muted">{tr("No source files in this scan.", "這次掃描沒有來源檔案。")}</p>}
    </details>
    <section className="card">
      <h2>{tr("Scoped settings", "設定清單")}</h2>
      {filtered.length ? <div className="scroll"><table>
        <thead><tr>{["Key", "Scope", "State", "Value", "Source"].map((name) => <th key={name} scope="col">{name}</th>)}</tr></thead>
        <tbody>{filtered.slice(0, 300).map((record) => {
          const {key, value, candidates} = record;
          const candidate = filePath ? candidates.find(({definition}) => definition.source.path === filePath) : candidates[0];
          const source = candidate?.definition.source;
          const rendered = value.state === "known" ? stringifyWireJson(value.value?.value) : value.state;
          return <tr key={JSON.stringify([key.scope, key.owner, key.name])}>
            <td><button type="button" onClick={() => onSetting(record)}>{key.name}</button></td>
            <td>{key.scope}:{key.owner}</td>
            <td><span className={"state " + value.state}>{value.state.replaceAll("_", " ")}</span></td>
            <td>{rendered}</td>
            <td>{source ? source.path + ":" + source.line : "—"}</td>
          </tr>;
        })}</tbody>
      </table></div> : <p className="empty">{tr("No matching settings.", "找不到符合條件的設定。")}</p>}
      {filtered.length > 300 && <p className="muted">{tr("Showing the first 300 settings.", "顯示前 300 筆設定。")}</p>}
    </section>
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderConfigExplorer(props: ExplorerProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<ConfigExplorer {...props} />));
  return panel;
}

export function clearConfigExplorer() {
  root?.unmount();
  root = undefined;
}
