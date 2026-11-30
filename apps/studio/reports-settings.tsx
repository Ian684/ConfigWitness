import {useRef} from "react";
import {flushSync} from "react-dom";
import {createRoot, type Root} from "react-dom/client";

export type ReportFormat = "json" | "html" | "sarif";

interface Capabilities {
  workspace: boolean;
  diff: boolean;
  scenario_comparison: boolean;
  repair_apply: boolean;
  demo_replay: boolean;
  launch_scan_limits?: {files: number; bytes_per_file: number; depth: number};
  active_job_limit: number;
  job_deadline_seconds: number;
}

interface ReportsSettingsProps {
  language: string;
  theme: string;
  hasAnalysis: boolean;
  canExportDemo: boolean;
  capabilities: Capabilities;
  documentation: {support_markdown: string; security_markdown: string} | null;
  onExport: (format: ReportFormat) => void;
  onExportDemo: () => void;
  onLanguage: (language: string) => void;
  onTheme: (theme: string) => void;
  canClear: () => boolean;
  onClear: () => void;
  onLoadDocumentation: () => void;
}

function Summary({rows}: {rows: readonly (readonly [string, string])[]}) {
  return <dl>{rows.flatMap(([label, text]) => [<dt key={label + "-title"}>{label}</dt>, <dd key={label}>{text}</dd>])}</dl>;
}

function ReportsSettings(props: ReportsSettingsProps) {
  const {language, theme, hasAnalysis, canExportDemo, capabilities, documentation} = props;
  const tr = (en: string, zh: string) => language === "zh" ? zh : en;
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const clearButton = useRef<HTMLButtonElement>(null);
  const limits = capabilities.launch_scan_limits;
  const availability = (enabled: boolean) => enabled
    ? tr("Available", "可用") : tr("Unavailable in this session", "此工作階段無法使用");
  const formats: ReportFormat[] = ["json", "html", "sarif"];

  return <>
    <section className="card">
      <h2>{tr("Export", "匯出")}</h2>
      {hasAnalysis ? <div className="filters">
        {formats.map((format) => <button type="button" key={format}
          aria-label={tr("Export " + format.toUpperCase() + " report", "匯出 " + format.toUpperCase() + " 報告")}
          onClick={() => props.onExport(format)}>{format.toUpperCase()}</button>)}
        {canExportDemo && <button type="button" onClick={props.onExportDemo}>{tr("Download demo PNG", "下載範例 PNG")}</button>}
      </div> : <p className="empty">{tr("Analyze a workspace first.", "請先分析工作區。")}</p>}
    </section>
    <section className="card">
      <h2>{tr("Display", "顯示設定")}</h2>
      <div className="filters">
        <select id="studio-language" aria-label={tr("Language", "語言")} value={language}
          onChange={(event) => props.onLanguage(event.currentTarget.value)}>
          <option value="en">English</option><option value="zh">繁體中文</option>
        </select>
        <select id="studio-theme" aria-label={tr("Theme", "主題")} value={theme}
          onChange={(event) => props.onTheme(event.currentTarget.value)}>
          <option value="dark">{tr("Dark", "深色")}</option><option value="light">{tr("Light", "淺色")}</option>
        </select>
      </div>
    </section>
    {limits && <section className="card">
      <h2>{tr("Resource limits", "資源上限")}</h2>
      <Summary rows={[
        [tr("Launch scenario file limit", "啟動情境檔案數"), String(limits.files)],
        [tr("Bytes per file", "每檔案位元組數"), String(limits.bytes_per_file)],
        [tr("Directory depth", "目錄深度"), String(limits.depth)],
        [tr("Concurrent jobs", "同時執行工作數"), String(capabilities.active_job_limit)],
        [tr("Standard job timeout (s)", "一般工作逾時（秒）"), String(capabilities.job_deadline_seconds)],
      ]} />
    </section>}
    <section className="card">
      <h2>{tr("Session cache", "工作階段快取")}</h2>
      <button type="button" ref={clearButton} onClick={() => {
        if (!props.canClear() || !dialog.current || dialog.current.open) return;
        dialog.current.showModal();
        cancel.current?.focus();
      }}>{tr("Clear session cache", "清除工作階段快取")}</button>
      <dialog ref={dialog} className="card" aria-labelledby="cache-clear-heading" onClose={() => clearButton.current?.focus()}>
        <h2 id="cache-clear-heading">{tr("Clear session cache?", "要清除工作階段快取嗎？")}</h2>
        <p className="muted">{tr("This removes cached analyses and job results for this session.", "這會清除目前工作階段快取的分析與工作結果。")}</p>
        <div className="filters">
          <button type="button" ref={cancel} onClick={() => dialog.current?.close()}>{tr("Cancel", "取消")}</button>
          <button type="button" className="primary" onClick={() => {
            dialog.current?.close();
            props.onClear();
          }}>{tr("Clear cached results", "清除快取結果")}</button>
        </div>
      </dialog>
    </section>
    {limits && <section className="card">
      <h2>{tr("Session capabilities", "工作階段功能")}</h2>
      <Summary rows={[
        [tr("Local workspace", "本機工作區"), availability(capabilities.workspace)],
        [tr("Revision comparison", "版本比較"), availability(capabilities.diff)],
        [tr("Scenario drift comparison", "情境漂移比較"), availability(capabilities.scenario_comparison)],
        [tr("Apply verified repairs", "套用已驗證修復"), availability(capabilities.repair_apply)],
        [tr("Isolated demo replay", "隔離範例重播"), availability(capabilities.demo_replay)],
      ]} />
    </section>}
    <section className="card">
      <h2>{tr("Privacy and support", "隱私與支援")}</h2>
      <ul>
        <li>{tr("Analysis runs locally. Studio connects through a loopback session.", "分析在本機執行，Studio 透過本機迴路連線。")}</li>
        <li>{tr("Reports redact sensitive values and preserve setting names and relative source paths.", "報告會遮蔽敏感值，並保留設定名稱與來源的相對路徑。")}</li>
        <li>{tr("Analysis results stay in session memory. Language and theme are stored in this browser.", "分析結果保留在工作階段記憶體。語言與主題設定儲存在此瀏覽器。")}</li>
      </ul>
      {documentation ? <>
        <details id="support-matrix"><summary>{tr("Support matrix", "支援範圍")}</summary><pre>{documentation.support_markdown}</pre></details>
        <details id="security-model"><summary>{tr("Security model", "安全模型")}</summary><pre>{documentation.security_markdown}</pre></details>
      </> : <button type="button" onClick={props.onLoadDocumentation}>{tr("Load offline documentation", "載入離線說明")}</button>}
    </section>
  </>;
}

const panel = document.createElement("div");
let root: Root | undefined;

export function renderReportsSettings(props: ReportsSettingsProps): HTMLElement {
  const mounted = root ??= createRoot(panel);
  flushSync(() => mounted.render(<ReportsSettings {...props} />));
  return panel;
}

export function clearReportsSettings() {
  root?.unmount();
  root = undefined;
}
