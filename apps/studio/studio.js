
"use strict";

const byId = (id) => document.getElementById(id);
const root = byId("main");
const side = byId("inspector");
const S = {language: localStorage.getItem("cw-language") || "en", view: "overview", target: "demo",
  job: null, scan: null, analysis: null, graph: null, capabilities: {}, query: "", scope: "", filePath: "",
  diff: null, witness: null, repair: null, coverage: null, comparison: null, receipt: null, benchmark: null, finding: "",
  benchmarkCatalog: null, benchmarkId: "", benchmarkLoading: false,
  documentation: null,
  graphFilter: "", graphDirection: "forward", resultStatus: "", type: "",
  scenarioDraft: null, draftBase: null, draftResult: null, draftComparison: null, witnessDomains: {}};
const tr = (english, chinese) => S.language === "zh" ? chinese : english;
const pages = [
  ["overview","Overview","總覽"], ["config","Config Explorer","設定探索"],
  ["graph","Dependency Graph","依賴圖"], ["diff","Semantic Diff","語意差異"],
  ["findings","Findings Inspector","診斷"], ["witness","Counterexample Lab","反例搜尋"],
  ["repair","Repair Lab","修復預覽"], ["coverage","Scenario & Coverage","情境與涵蓋範圍"],
  ["replay","Benchmark & Replay","基準與重播"], ["reports","Reports & Settings","報告與設定"]
];
const fragment = new URLSearchParams(location.hash.slice(1));
const provided = fragment.get("session");
if (provided) {
  sessionStorage.setItem("cw-session", provided);
  history.replaceState(null, "", "/");
}
const session = sessionStorage.getItem("cw-session");
document.documentElement.dataset.theme = localStorage.getItem("cw-theme") || "dark";
const label = (key) => key ? key.scope + ":" + key.owner + " " + key.name : "—";
const identity = (key) => JSON.stringify([key.scope,key.owner,key.name]);
const valueText = (value) => value?.state === "known" ? stringifyWireJson(value.value.value) : value?.state || "—";

function parseWireJson(text) {
  return JSON.parse(text, (_key, value, context) => {
    if (typeof value !== "number" || !Number.isInteger(value) || Number.isSafeInteger(value)) return value;
    if (!context || typeof JSON.rawJSON !== "function") {
      throw new Error(tr("This browser cannot preserve the exact integer in this document.",
        "此瀏覽器無法保留文件中的完整整數。"));
    }
    return /^-?\d+$/.test(context.source) ? BigInt(context.source) : value;
  });
}

function stringifyWireJson(value, space) {
  return JSON.stringify(value, (_key, item) =>
    typeof item === "bigint" ? JSON.rawJSON(item.toString()) : item, space);
}
const input = (labelText, value = "", type = "text") => {
  const field = element("input", {type, placeholder: labelText, "aria-label": labelText});
  field.value = value;
  return field;
};
function element(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, value);
  for (const child of children.flat()) if (child !== null && child !== undefined) node.append(child);
  return node;
}
function button(title, handler, extra = {}) {
  const node = element("button", {type: "button", ...extra}, title);
  node.addEventListener("click", handler);
  return node;
}
function select(name, current, values, changed) {
  const node = element("select", {"aria-label":name});
  for (const [value,text] of values) node.append(element("option",{value},text));
  node.value = current;
  node.addEventListener("change", () => changed(node.value));
  return node;
}
function badge(status) { return element("span",{class:"state " + status},status.replaceAll("_"," ")); }
function card(title, ...content) { return element("section",{class:"card"},element("h2",{},title),content); }
function muted(message) { return element("p",{class:"muted"},message); }
function empty(message) { return element("p",{class:"empty"},message); }
function table(columns, rows) {
  return element("div",{class:"scroll"},element("table",{},
    element("thead",{},element("tr",{},columns.map((column) => element("th",{scope:"col"},column)))),
    element("tbody",{},rows.map((row) => element("tr",{},row.map((cell) => element("td",{},cell)))))));
}
function details(entries) {
  return element("dl",{},entries.flatMap(([term,value]) => [element("dt",{},term),element("dd",{},value)]));
}
function source(item) { return item ? item.path + ":" + item.line : "—"; }
function inspect(title, content) {
  side.hidden = false;
  side.replaceChildren(element("h2",{},title),content,button(tr("Close","關閉"), () => {side.hidden=true;}, {class:"secondary"}));
}
function status(message, bad = false, canCancel = true) {
  const line = byId("status");
  line.dataset.error = String(bad);
  line.textContent = message;
  if (S.job && canCancel) line.append(" ", button(tr("Cancel","取消"), () => cancel().catch((error) => status(error.message,true))));
}
async function api(path, method = "GET", body, asText = false) {
  const headers = {"Authorization":"Bearer " + session};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch("/api/v1/" + path, {method, headers, body:body === undefined ? undefined : stringifyWireJson(body)});
  if (asText && response.ok) return response.text();
  let data;
  try { data = parseWireJson(await response.text()); }
  catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
    throw new Error(tr("Studio request failed","Studio 請求失敗"));
  }
  if (!response.ok) throw new Error(data.error || tr("Studio request failed","Studio 請求失敗"));
  return data;
}
async function cancel() {
  if (S.job) await api("jobs/" + S.job, "DELETE");
}
async function runJob(path, body, success) {
  if (S.job || S.requesting) return;
  S.requesting = true;
  try {
    const {job_id:id} = await api(path,"POST",body);
    S.job = id;
    status(tr("Analysis is running","正在分析"));
    for (;;) {
      const job = await api("jobs/" + id);
      if (job.status === "complete") {
        S.job = null;
        await success(job.result);
        status(tr("Analysis complete","分析完成"));
        render();
        return;
      }
      if (job.status === "cancelling") {
        status(tr("Cancelling analysis","正在取消分析"), false, false);
      } else if (job.status === "cancelled") {
        S.job = null;
        status(tr("Analysis cancelled","已取消分析"));
        return;
      } else if (job.status !== "running") {
        S.job = null;
        status(job.error || tr("Analysis timed out","分析逾時"), true);
        return;
      }
      await new Promise((resolve) => window.setTimeout(resolve, 220));
    }
  } catch (error) {
    S.job = null;
    status(error.message, true);
  } finally {
    S.requesting = false;
  }
}
async function analyze(profiles) {
  if (S.job || S.requesting) return;
  const target = byId("workspace").value;
  if (target!==S.target) {
    S.witness=null;
    S.repair=null;
  }
  S.target = target;
  S.scan = null;
  S.analysis = null;
  S.graph = null;
  S.coverage = null;
  S.filePath = "";
  side.hidden = true;
  render();
  const arguments_ = {workspace:S.target};
  if (Array.isArray(profiles)) arguments_.profiles=profiles;
  await runJob("analyses",arguments_, async ({analysis_id:id}) => {
    S.analysis = id;
    [S.scan,S.graph,S.coverage] = await Promise.all([
      api("analyses/"+id),api("analyses/"+id+"/graph"),api("analyses/"+id+"/coverage"),
    ]);
  });
}
function go(view) {
  S.view = view;
  side.hidden = true;
  render();
  root.focus();
}
function render() {
  document.documentElement.lang = S.language === "zh" ? "zh-Hant" : "en";
  byId("workspace-label").textContent = tr("Workspace","工作區");
  byId("analyze").textContent = tr("Analyze","分析");
  byId("global-search").placeholder = tr("Search keys, services, files","搜尋鍵、服務、檔案");
  byId("workspace").options[0].textContent = tr("Demo project","範例專案");
  if (byId("workspace").options.length > 1) byId("workspace").options[1].textContent = tr("Local workspace","本機工作區");
  byId("navigation").replaceChildren(...pages.map(([id,en,zh]) =>
    button(tr(en,zh), () => go(id), {"aria-current":S.view===id ? "page":"false"})));
  const page = pages.find(([name]) => name === S.view);
  const id = S.scan?.scenario_id;
  root.replaceChildren(element("div",{class:"hero"},element("div",{},element("h1",{},tr(page[1],page[2])),
    id ? muted(tr("Scenario","情境") + " · " + id) : null),
    S.target === "demo" ? element("span",{class:"badge demo"},"DEMO") : null));
  const views = {overview,config,graph,diff,findings,witness,repair,coverage,replay,reports};
  views[S.view]();
}
function overviewMetrics() {
  return [
    [tr("Scanned files","已掃描檔案"),S.scan.files.length,"config"],
    [tr("Known settings","已知設定"),S.coverage.values.known,"config"],
    [tr("Coverage gaps","涵蓋缺口"),S.scan.issues.length,"coverage"],
    [tr("Findings","診斷"),S.scan.findings.length,"findings"],
  ];
}
function overview() {
  if (!S.scan) return root.append(empty(tr("Select a workspace to analyze.","請選擇要分析的工作區。")));
  root.append(element("div",{class:"grid"},overviewMetrics().map(([caption,count,target]) => {
    const tile = button("", () => go(target), {class:"metric"});
    tile.append(element("span",{},caption), element("strong",{},String(count)));
    return tile;
  })));
  const rows = S.scan.findings.slice(0,8).map((finding) => findingRow(finding));
  const pipeline = S.graph.edges.slice(0,5).map((edge) => [button(label(edge.from), () => showEdge(edge)),label(edge.to),edge.kind]);
  root.append(element("div",{class:"columns"},
    card(tr("Recent findings","這次分析的診斷"), rows.length ? findingTable(rows) : empty(tr("No findings in this scan.","本次掃描沒有診斷。"))),
    card(tr("Configuration links","設定依賴"),pipeline.length ? table(["From","To","Kind"],pipeline) : empty(tr("No supported edges.","沒有可建立的依賴邊。")),
      button(tr("Open graph","開啟依賴圖"), () => go("graph")))));
}
function config() {
  if (!S.scan) return root.append(empty(tr("Analyze a workspace first.","請先分析工作區。")));
  const scopes = [...new Set(S.scan.values.map(({key}) => key.scope))].sort();
  const scope = select(tr("Scope","範圍"),S.scope,[["",tr("All scopes","所有範圍")],...scopes.map((name)=>[name,name])],(name)=>{ S.scope=name;render(); });
  const valueStates = [...new Set(S.scan.values.map(({value})=>value.state))].sort();
  const filter = select(tr("Value state","設定狀態"),S.type,[["",tr("All value states","所有設定狀態")],...valueStates.map((name)=>[name,name])],(name)=>{S.type=name;render();});
  const query = S.query.toLowerCase().trim();
  const filtered = S.scan.values.filter(({key,value,candidates}) =>
    (!S.scope || key.scope===S.scope) && (!S.type || value.state===S.type) &&
    (!S.filePath || candidates.some(({definition}) => definition.source.path === S.filePath)) &&
    (!query || [label(key),...candidates.map(({definition})=>definition.source.path)].join(" ").toLowerCase().includes(query)));
  const rows = filtered.slice(0,300).map((record) => [
    button(record.key.name, () => showValue(record)), record.key.scope + ":" + record.key.owner,
    badge(record.value.state), valueText(record.value), source((S.filePath
      ? record.candidates.find(({definition}) => definition.source.path === S.filePath)
      : record.candidates[0])?.definition.source)
  ]);
  const clear = S.filePath ? button(tr("Clear file filter", "清除檔案篩選"), () => {
    S.filePath = "";
    side.hidden = true;
    render();
    root.querySelector("#source-files > summary")?.focus();
  }) : null;
  root.append(element("div",{class:"filters"},scope,filter,clear), sourceFiles(S.scan.files), card(tr("Scoped settings","設定清單"),
    rows.length ? table(["Key","Scope","State","Value","Source"],rows) : empty(tr("No matching settings.","找不到符合條件的設定。")),
    filtered.length>rows.length ? muted(tr("Showing the first 300 settings.","顯示前 300 筆設定。")) : null));
}

function sourceFiles(files) {
  const tree = {folders: new Map(), files: []};
  for (const file of files) {
    const parts = file.path.split("/");
    const name = parts.pop();
    let node = tree;
    for (const folder of parts) {
      if (!node.folders.has(folder)) node.folders.set(folder, {folders: new Map(), files: []});
      node = node.folders.get(folder);
    }
    node.files.push([name, file]);
  }

  function branch(node, path) {
    return element("ul", {class:"file-tree"},
      node.files.map(([name, file]) => element("li", {}, button(name, () => {
        S.filePath = file.path;
        render();
        showFileEvidence(file);
        root.querySelector('#source-files [aria-pressed="true"]')?.focus();
      }, {"aria-pressed": String(file.path === S.filePath)}))),
      Array.from(node.folders, ([name, child]) => {
        const directory = path + name + "/";
        return element("li", {}, element("details", S.filePath.startsWith(directory) ? {open:""} : {},
          element("summary", {}, name), branch(child, directory)));
      }));
  }

  return element("details", S.filePath ? {id:"source-files", class:"card", open:""} : {id:"source-files", class:"card"},
    element("summary", {}, tr("Source files", "來源檔案")),
    files.length ? branch(tree, "") : muted(tr("No source files in this scan.", "這次掃描沒有來源檔案。")));
}

function showFileEvidence(file) {
  const definitions = S.scan.values.flatMap(({key, candidates}) => candidates
    .filter(({definition}) => definition.source.path === file.path)
    .map((candidate) => ({key, ...candidate})));
  definitions.sort((left, right) => left.definition.source.line - right.definition.source.line
    || left.definition.source.column - right.definition.source.column);
  const matches = definitions.slice(0, 80).map(({key, definition, status}) => [
    source(definition.source) + ":" + definition.source.column, label(key), badge(status), valueText(definition.value),
  ]);
  const issues = S.scan.issues.filter((issue) => issue.path === file.path);
  inspect(file.path, element("div", {},
    details([[tr("File type", "檔案類型"), file.kind], [tr("Observed items", "觀察項目"), String(file.observed_items)]]),
    element("h3", {}, tr("Setting evidence", "設定來源證據")),
    matches.length ? table([tr("Location", "位置"), tr("Setting", "設定"), tr("State", "狀態"), tr("Value", "值")], matches)
      : muted(tr("No scoped settings were extracted from this file.", "這個檔案沒有提取出具作用域的設定。")),
    definitions.length > matches.length ? muted(tr("Showing the first 80 definitions.", "顯示前 80 筆設定定義。")) : null,
    issues.map((issue) => element("p", {}, badge(issue.kind)))));
}
function showValue(record) {
  inspect(label(record.key),element("div",{},
    details([["Value",valueText(record.value)],["State",badge(record.value.state)]]),
    element("h3",{},tr("Candidate sources","候選來源")),
    ...record.candidates.map(({definition,status}) => element("p",{},
      element("code",{},source(definition.source)), element("br"),status+" · "+definition.precedence_rule,
      element("br"),element("code",{},valueText(definition.value))))));
}
function showEdge(edge) {
  inspect(tr("Dependency evidence","依賴證據"),details([
    ["From",label(edge.from)],["To",label(edge.to)],["Kind",edge.kind],["Guard",edge.guard],
    ["Evidence",edge.evidence],["Source",source(edge.source)]
  ]));
}
function graph() {
  if (!S.graph) return root.append(empty(tr("Analyze a workspace first.","請先分析工作區。")));
  const search = input(tr("Filter graph by key","依設定鍵篩選圖形"), S.graphFilter);
  const direction = select(tr("Slice direction","追蹤方向"),S.graphDirection,
    [["forward",tr("Downstream","下游")],["backward",tr("Upstream","上游")]],(value)=>{S.graphDirection=value;render();});
  const update = ()=>{S.graphFilter=search.value;render();};
  search.addEventListener("change",update);
  const all = S.graph.edges;
  const enabled = all.filter((edge)=>edge.guard!=="false_in_model");
  let filtered = all;
  if (S.graphFilter.trim()) {
    const text = S.graphFilter.toLowerCase();
    const matching = new Set(enabled.flatMap((edge)=>[edge.from,edge.to]).filter((key)=>label(key).toLowerCase().includes(text)).map(identity));
    const steps = [...matching];
    const directionKeys = (edge)=>S.graphDirection==="forward"?[identity(edge.from),identity(edge.to)]:[identity(edge.to),identity(edge.from)];
    const index = new Map();
    for (const edge of enabled) {
      const [from,to] = directionKeys(edge);
      if (!index.has(from)) index.set(from,[]);
      index.get(from).push(to);
    }
    for (let i=0;i<steps.length && i<1000;i++) for (const next of index.get(steps[i])||[]) {
      if (!matching.has(next)) { matching.add(next); steps.push(next); }
    }
    filtered = enabled.filter((edge)=>directionKeys(edge).every((key)=>matching.has(key)));
  }
  const visible = filtered.slice(0,90);
  const canvas = element("canvas",{tabindex:"0","aria-label":tr("Configuration dependency graph","設定依賴圖")});
  const controls = element("div",{class:"filters"},search,button(tr("Filter","套用篩選"),update),direction);
  root.append(controls,card(tr("Dependencies","依賴關係"),
    visible.length ? canvas : empty(tr("No matching connections.","找不到符合條件的依賴。")),
    muted(tr("Solid lines indicate observed or derived links. Dashed lines have a guard or uncertain evidence.","實線代表觀察或推導的關係，虛線代表受條件限制或證據未確定。")),
    filtered.length>visible.length ? muted(tr("Showing the first 90 connections.","顯示前 90 條依賴。")) : null));
  if (visible.length) {
    const model = drawGraph(canvas,visible);
    controls.append(button("+",()=>model.zoom(1.2),{"aria-label":"Zoom in"}),button("−",()=>model.zoom(1/1.2),{"aria-label":"Zoom out"}));
    root.append(card(tr("Edge evidence","依賴證據"),table(["From","To","Guard"],visible.map((edge)=>[
      button(label(edge.from),()=>showEdge(edge)),label(edge.to),edge.guard
    ]))));
  }
}
function drawGraph(canvas, edges) {
  const context = canvas.getContext("2d");
  const keys = new Map();
  for (const edge of edges) for (const key of [edge.from,edge.to]) keys.set(identity(key),key);
  const scopes = [...new Set([...keys.values()].map((key)=>key.scope))].sort();
  let scale=1,dx=0,dy=0,positions=new Map(),down=null;
  function draw() {
    const ratio=window.devicePixelRatio||1, w=canvas.clientWidth, h=canvas.clientHeight;
    canvas.width=w*ratio;canvas.height=h*ratio;
    context.setTransform(ratio,0,0,ratio,0,0);
    context.translate(dx,dy);
    context.scale(scale,scale);
    positions=new Map();
    const tones=getComputedStyle(document.documentElement);
    scopes.forEach((scope,col)=>{
      const list=[...keys].filter(([,key])=>key.scope===scope);
      list.forEach(([id,key],row)=>positions.set(id,{x:(col+0.5)*w/scopes.length,y:28+(row+0.5)*Math.max(21,(h-55)/list.length),key}));
    });
    context.lineWidth=1.3;
    for (const edge of edges) {
      const a=positions.get(identity(edge.from)), b=positions.get(identity(edge.to));
      const d=Math.hypot(b.x-a.x,b.y-a.y);
      if (d<1) continue;
      const ux=(b.x-a.x)/d,uy=(b.y-a.y)/d;
      context.strokeStyle=tones.getPropertyValue("--blue").trim();
      context.globalAlpha=edge.guard==="always" ? .66 : .45;
      context.setLineDash(edge.guard==="always" ? [] : [5,5]);
      const x=b.x-8*ux,y=b.y-8*uy;
      context.beginPath();context.moveTo(a.x+6*ux,a.y+6*uy);context.lineTo(x,y);
      context.lineTo(x-6*ux+4*uy,y-6*uy-4*ux);
      context.moveTo(x,y);context.lineTo(x-6*ux-4*uy,y-6*uy+4*ux);context.stroke();
    }
    context.setLineDash([]);context.globalAlpha=1;
    context.font="12px Segoe UI, sans-serif";context.textAlign="center";
    for (const {x,y,key} of positions.values()) {
      context.fillStyle=tones.getPropertyValue("--blue").trim();
      context.beginPath();context.arc(x,y,4,0,Math.PI*2);context.fill();
      context.fillStyle=tones.getPropertyValue("--ink").trim();
      context.fillText(key.name.slice(0,30),x,y+17);
    }
    scopes.forEach((scope,col)=>{context.fillStyle=tones.getPropertyValue("--muted").trim();context.fillText(scope,(col+.5)*w/scopes.length,20);});
  }
  const zoom=(factor)=>{scale=Math.min(3,Math.max(.45,scale*factor));draw();};
  canvas.addEventListener("pointerdown",(event)=>{down={x:event.clientX,y:event.clientY,moved:false};canvas.setPointerCapture(event.pointerId);});
  canvas.addEventListener("pointermove",(event)=>{if(down){dx+=event.clientX-down.x;dy+=event.clientY-down.y;down={x:event.clientX,y:event.clientY,moved:true};draw();}});
  canvas.addEventListener("pointerup",(event)=>{if(down&&!down.moved){
    const rect=canvas.getBoundingClientRect(),x=(event.clientX-rect.left-dx)/scale,y=(event.clientY-rect.top-dy)/scale;
    for(const point of positions.values()) if(Math.hypot(x-point.x,y-point.y)<13){
      const edge=edges.find((edge)=>identity(edge.from)===identity(point.key)||identity(edge.to)===identity(point.key));
      if(edge)showEdge(edge);break;
    }
  }down=null;});
  canvas.addEventListener("pointercancel",()=>{down=null;});
  canvas.addEventListener("keydown",(event)=>{if(event.key==="+"||event.key==="=")zoom(1.2);if(event.key==="-")zoom(1/1.2);});
  draw();
  return {zoom};
}
function diff() {
  if (!S.capabilities.diff) return root.append(empty(tr("Start Studio with a Git workspace to compare revisions.","啟動 Studio 時指定 Git 工作區，即可比較提交。")));
  const left=input(tr("Base revision","基準提交"),"HEAD~1"), right=input(tr("Head revision","目標提交"),"HEAD");
  root.append(element("div",{class:"filters"},left,right,button(tr("Compare","比較"),()=>runJob("diff",{base:left.value,head:right.value},(result)=>{S.diff=result;}),{class:"primary"})));
  if (!S.diff) return;
  const report=S.diff;
  root.append(card(tr("Effective changes","有效設定差異"),report.keys.length?
    table(["Key","Change","Before","After"],report.keys.slice(0,300).map((change)=>[
      button(label(change.key),()=>inspect(label(change.key),element("div",{},details([
        ["Effective",change.effective],["Definitions",String(change.definitions_changed)],["Provenance",String(change.provenance_changed)],
        ["Links",String(change.links_changed)]]),element("h3",{},"Downstream"),
        ...(change.head_impact?.nodes||[]).map((node)=>button(label(node.key),()=>showEdge(node.via)))))),
      badge(change.effective),valueText(change.base_value),valueText(change.head_value)
    ])):empty(tr("No effective or evidence changes in this subset.","這個分析範圍內沒有有效設定或證據變動。"))),
    card(tr("File changes","檔案變動"),table(["Status","Previous path","Path"],report.syntax.slice(0,300).map((item)=>[item.status,item.previous_path||"—",item.path]))));
}
function findingRow(finding, onSelect = () => showFinding(finding)) {
  return [button(finding.rule+" · "+finding.rule_id,onSelect),badge(finding.status),finding.severity,source(finding.sources[0])];
}
function findingTable(rows) { return table(["Rule","Status","Severity","Source"],rows); }
function showFinding(finding, activeAnalysis = true) {
  if (activeAnalysis) S.finding=finding.rule_id;
  const keys = finding.keys.map((key) => activeAnalysis
    ? button(label(key),()=>{S.filePath="";S.query=key.name;byId("global-search").value=key.name;go("config");})
    : element("p",{},element("code",{},label(key))));
  inspect(finding.rule,element("div",{},element("p",{},finding.message),
    details([["Status",badge(finding.status)],["Severity",finding.severity],["Rule",finding.rule_id]]),
    element("h3",{},"Evidence"),...finding.sources.map((item)=>element("p",{},element("code",{},source(item)))),
    ...keys));
}
function comparisonTable(findings) {
  return findingTable(findings.map((finding) => findingRow(finding, () => showFinding(finding,false))));
}
function findings() {
  if (!S.scan) return root.append(empty(tr("Analyze a workspace first.","請先分析工作區。")));
  const values=[...new Set(S.scan.findings.map((finding)=>finding.status))];
  const choices=[["",tr("All statuses","所有狀態")],...values.map((state)=>[state,state])];
  const control=select(tr("Finding status","診斷狀態"),S.resultStatus,choices,(value)=>{S.resultStatus=value;render();});
  const rows=S.scan.findings.filter((finding)=>!S.resultStatus||finding.status===S.resultStatus).map((finding)=>findingRow(finding));
  root.append(element("div",{class:"filters"},control),card(tr("Findings","診斷結果"),rows.length?findingTable(rows):empty(tr("No matching findings.","沒有符合條件的診斷。"))));
}
function witness() {
  const rule=input(tr("Rule identifier (optional)","規則識別碼（選填）"),S.finding);
  const max=input(tr("Maximum results","最多反例數"),"1","number");
  max.min=1;max.max=10;
  const timeout=input(tr("Time limit (seconds)","時間上限（秒）"),"3","number");
  timeout.min=1;timeout.max=15;
  const allowed=S.target==="demo"||S.capabilities.witnesses;
  if (!allowed) return root.append(empty(tr("Start Studio with a rule book to search a local workspace.","請在啟動 Studio 時指定規則檔，再搜尋本機工作區。")));
  const target=S.target;
  const caption=tr("Finite domain JSON","有限域 JSON");
  const domain=element("textarea",{"aria-label":caption,rows:8,spellcheck:"false"});
  domain.value=S.witnessDomains[target] || "";
  domain.addEventListener("input",()=>{S.witnessDomains[target]=domain.value;});
  const hasDefault=target==="demo"||S.capabilities.witness_default_domain;
  root.append(element("div",{class:"filters"},rule,element("label",{class:"control"},tr("Results","筆數"),max),
    element("label",{class:"control"},tr("Seconds","秒數"),timeout),button(tr("Search finite domain","搜尋有限域"),
    ()=>{
      const text=domain.value.trim();
      let custom;
      if (text) {
        try { custom=parseWireJson(text); }
        catch (error) {
          return status(error instanceof SyntaxError
            ? tr("Finite domain JSON is invalid.","有限域 JSON 格式錯誤。") : error.message,true);
        }
        if (!custom || typeof custom !== "object" || Array.isArray(custom)) {
          return status(tr("Enter a finite domain JSON object.","請輸入有限域 JSON 物件。"),true);
        }
      } else if (!hasDefault) {
        return status(tr("Enter a finite domain before searching.","請先輸入有限域，再開始搜尋。"),true);
      }
      const body={workspace:target,rule_id:rule.value||null,max_results:Number(max.value),timeout:Number(timeout.value),domain:custom};
      if (new TextEncoder().encode(stringifyWireJson(body)).length > 4096) {
        return status(tr("This domain exceeds the Studio request limit.","這份有限域超出 Studio 的請求大小上限。"),true);
      }
      runJob("witnesses",body,(result)=>{S.witness=result;});
    },{class:"primary"})));
  const editor=element("details",{});
  editor.open=Boolean(domain.value.trim())||!hasDefault;
  editor.append(element("summary",{},tr("Edit finite domain","編輯有限域")),
    element("label",{class:"draft-field"},caption,domain),
    hasDefault ? muted(tr("Leave blank to use the configured domain.","保留空白時使用已指定的有限域。")) : null);
  if (target==="demo") editor.append(button(tr("Load demo domain","載入範例有限域"),async()=>{
    try {
      domain.value=stringifyWireJson(await api("domains/demo"),2);
      S.witnessDomains[target]=domain.value;
    } catch (error) { status(error.message,true); }
  }));
  root.append(card(tr("Finite domain","有限域"),editor));
  if (!S.witness)return;
  const result=S.witness.queries[0];
  root.append(card(tr("Search result","搜尋結果"),details([["Status",badge(result.status)],["Nodes",String(result.visited_nodes)],
    ["Optimal",String(result.optimal)],["Reason",result.reason||"—"]]),
    button(tr("Export witness","匯出反例"),()=>download("witness.json",stringifyWireJson(S.witness,2),"application/json"))));
  for (const row of result.witnesses) root.append(card(tr("Verified assignment","已驗證的設定組合"),
    table(["Key","Value"],row.assignment.map((assignment)=>[label(assignment.key),valueText(assignment.value)])),
    element("h3",{},tr("Changes from baseline","相對於基準的變更")),
    element("pre",{},stringifyWireJson(row.delta,2))));
}
function repair() {
  if (!S.capabilities.repairs || S.target!=="local") return root.append(empty(tr("Select a local workspace configured with rules and a repair domain.","請選擇已指定規則檔與修復有限域的本機工作區。")));
  const rule=input(tr("Finding or rule identifier","診斷或規則識別碼"),S.finding);
  const path=input(tr("Allowed file","允許修改的檔案"),".env.example");
  root.append(element("div",{class:"filters"},rule,path,button(tr("Preview","預覽"),()=>runJob("repairs",
    {rule_id:rule.value,allowed:[path.value]},(result)=>{S.repair=result;}),{class:"primary"})));
  if (!S.repair)return;
  root.append(card(tr("Verification","驗證結果"),details([["Status",badge(S.repair.status)],["Considered",String(S.repair.considered)],
    ["Rejected by protection",String(S.repair.rejected_protected)]])));
  for (const candidate of S.repair.candidates) root.append(card(candidate.path,
    details([["Weight",String(candidate.cost.weight)],["After analysis",candidate.after_analysis_id]]),element("pre",{},candidate.patch),
    S.capabilities.repair_apply ? button(tr("Apply verified candidate","套用已驗證候選"),async()=>{
      if (!window.confirm(tr("Apply this exact patch and create a backup?","套用這份修復並建立備份？"))) return;
      try{
        const result=await api("repairs/apply","POST",{rule_id:S.repair.rule_id,allowed:[candidate.path],
          candidate:candidate.id,confirmed:true});
        S.repair=null;
        await analyze();
        status(tr("Repair applied. Backup","已套用修復。備份檔")+" "+result.backup);
      }catch(error){status(error.message,true);}
    }) : null));
}
function coverage() {
  if (!S.coverage) return root.append(empty(tr("Analyze a workspace first.","請先分析工作區。")));
  root.append(card(tr("Observed setting states","已觀察的設定狀態"),table(["State","Count"],Object.entries(S.coverage.values).map(([key,n])=>[badge(key),String(n)]))),
    card(tr("Coverage gaps","涵蓋缺口"),S.coverage.issues.length?table(["Kind","Path"],S.coverage.issues.map((issue)=>[issue.kind,issue.path||"—"])):muted(tr("No gaps reported in this subset.","這個分析範圍內沒有回報缺口。")),
      S.coverage.observed_test_coverage === null
        ? muted(tr("Observed test coverage is unknown.","目前沒有測試涵蓋率的觀察資料。"))
        : details([[tr("Executed combinations","已執行組合"),String(S.coverage.observed_test_coverage)],
          [tr("Expected combinations","預期組合"),String(S.coverage.observations.expected_combinations)]])));
  if (S.coverage.observations?.findings.length) {
    root.append(card(tr("Coverage findings","涵蓋範圍診斷"),findingTable(S.coverage.observations.findings.map((finding)=>findingRow(finding)))));
  }
  if (S.target==="local") {
    const profiles=input(tr("Comma-separated Compose profiles","Compose profiles（以逗號分隔）"));
    root.append(card(tr("Compose profile selection","Compose profile 選擇"),
      element("div",{class:"filters"},profiles,button(tr("Analyze with these profiles","以這些 profiles 分析"),
        ()=>analyze(profiles.value.split(",").map((value)=>value.trim()).filter(Boolean))))));
    root.append(scenarioDraft());
  }
  if (S.capabilities.scenario_comparison) {
    root.append(card(tr("Scenario drift","情境差異"),
      button(tr("Compare configured scenarios","比較指定的情境"),()=>runJob("scenario-comparison",{},(result)=>{S.comparison=result;})),
      S.comparison ? details([[tr("Base","基準"),S.comparison.base_scenario],[tr("Head","目標"),S.comparison.head_scenario]]) : null,
      S.comparison ? comparisonTable(S.comparison.findings) : null));
  }
}

function draftFile(caption, loaded) {
  const file = input(caption, "", "file");
  file.accept = ".json,application/json";
  file.addEventListener("change", async () => {
    const selected = file.files[0];
    if (!selected) return;
    let document;
    try {
      if (selected.size > 4096) throw new Error();
      document = await api("scenario-drafts/document", "POST", JSON.parse(await selected.text()));
    } catch {
      file.value = "";
      status(tr("Invalid scenario draft. Select a Studio draft JSON file up to 4 KB.","情境草稿無效。請選擇 4 KB 以內的 Studio 草稿 JSON 檔。"), true);
      return;
    }
    file.value = "";
    loaded(document.draft);
  });
  return element("label", {class:"draft-field"}, caption, file);
}

function scenarioDraft() {
  const title = tr("Scenario draft","情境草稿");
  const version = "configwitness-scenario-draft/1";
  if (!S.scenarioDraft) {
    return card(title, element("div",{class:"filters"},button(tr("Copy launch scenario","複製啟動情境"), async () => {
      try {
        S.scenarioDraft = await api("scenario-drafts/template");
        render();
      } catch (error) { status(error.message, true); }
    }), draftFile(tr("Import a scenario draft","匯入情境草稿"), (draft) => {
      S.scenarioDraft = draft;
      status(tr("Draft loaded","已載入草稿"));
      render();
    })));
  }
  const draft = S.scenarioDraft;
  const fields = [
    ["id", tr("Scenario ID","情境識別碼")],
    ["profiles", tr("Compose profiles","Compose profiles")],
    ["compose_files", tr("Compose files","Compose 檔案")],
    ["env_files", tr("Compose environment files","Compose 環境變數檔案")],
    ["environment_ref", tr("Host and process metadata path","主機與程序中繼資料路徑")],
    ["image_metadata_ref", tr("Image metadata path","映像中繼資料路徑")]
  ].map(([name, caption]) => {
    const multiline = Array.isArray(draft[name]);
    const field = multiline
      ? element("textarea", {"aria-label":caption, rows:2})
      : input(caption, draft[name] ?? "");
    if (multiline) field.value = draft[name].join("\n");
    field.addEventListener("input", () => {
      draft[name] = multiline
        ? field.value.split("\n").map((value) => value.trim()).filter(Boolean)
        : field.value.trim() || (name === "id" ? "" : null);
    });
    return element("label", {class:"draft-field"}, caption, field);
  });
  const fieldsHelp = tr(
    "Enter one profile or file per line. File paths are relative to the selected workspace. If metadata declares host settings, use the scenario ID recorded in that file.",
    "每行填寫一個 profile 或檔案。檔案路徑相對於選定的工作區。若中繼資料宣告主機設定，請使用該檔案中的情境識別碼。");
  const result = S.draftResult;
  const comparison = S.draftComparison;
  const head = S.capabilities.comparison_head;
  const base = S.draftBase;
  return card(title, muted(fieldsHelp), element("div",{class:"draft-fields"},fields),
    head && element("div", {class:"filters"},
      draftFile(tr("Import comparison base draft", "匯入比較用基準草稿"), (selected) => {
        const expected = S.capabilities.comparison_base;
        if (selected.id !== expected) {
          status(tr("The drift policy expects base ID", "差異政策要求基準識別碼為") + " " + expected, true);
          return;
        }
        S.draftBase = selected;
        S.draftComparison = null;
        render();
      }),
      base && muted(tr("Base draft loaded: ", "已載入基準草稿 ") + base.id),
      base && button(tr("Use launch scenario as base", "改用啟動情境當基準"), () => {
        S.draftBase = null;
        S.draftComparison = null;
        render();
      })),
    element("div",{class:"filters"},
      button(tr("Analyze draft","分析草稿"), () => runJob("scenario-drafts",draft,async ({analysis_id:id}) => {
        const report = await api("analyses/" + id);
        if (S.scenarioDraft === draft) S.draftResult = report;
      }), {class:"primary"}),
      head ? button(base ? tr("Compare drafts", "比較兩份草稿") : tr("Compare draft with launch","比較草稿與啟動情境"), () => {
        if (draft.id !== head) {
          status(tr("The drift policy expects draft ID","差異政策要求草稿識別碼為") + " " + head, true);
          return;
        }
        runJob("scenario-comparison",{draft, base_draft:base},(report) => {
          if (S.scenarioDraft === draft && S.draftBase === base) S.draftComparison = report;
        });
      }) : null,
      button(tr("Download draft","下載草稿"), async () => {
        try {
          const document = await api("scenario-drafts/document","POST",{schema_version:version,draft});
          download("scenario-draft.json", JSON.stringify(document), "application/json");
        } catch (error) { status(error.message, true); }
      }),
      button(tr("Discard draft","捨棄草稿"), () => {
        S.scenarioDraft = null;
        S.draftResult = null;
        S.draftComparison = null;
        render();
      })),
    result && element("section",{},
      element("h3",{},tr("Draft result","草稿結果")),
      details([[tr("Scenario","情境"),result.scenario_id],
        [tr("Scanned files","已掃描檔案"),String(result.files.length)],
        [tr("Findings","診斷"),String(result.findings.length)]]),
      result.issues.length ? table(
        [tr("Coverage gap","涵蓋缺口"),tr("Path","路徑")],
        result.issues.slice(0, 40).map((issue) => [issue.kind, issue.path || "—"])) : null),
    comparison && element("section",{id:"draft-comparison"},
      element("h3",{},tr("Draft drift","草稿差異")),
      details([[tr("Base","基準"),comparison.base_scenario],[tr("Head","目標"),comparison.head_scenario],
        [tr("Declared pairs","已宣告的比較項目"),String(comparison.declared_pairs)]]),
      comparison.findings.length ? comparisonTable(comparison.findings)
        : empty(tr("No drift findings for these pairs.","這些比較項目沒有回報差異。"))));
}

function replay() {
  const file=input(tr("Import a replay receipt","匯入重播紀錄"),"","file");
  file.accept=".json,application/json";
  file.addEventListener("change",async()=>{
    const selected=file.files[0];
    if(!selected||selected.size>32768)return status(tr("Select a small JSON receipt.","請選擇小型 JSON 紀錄。"),true);
    try{
      const receipt=JSON.parse(await selected.text());
      if(receipt.schema_version!=="configwitness-replay/1")throw new Error();
      S.receipt={status:receipt.status,reason:receipt.reason,runtime:receipt.runtime,oracle:receipt.oracle};
      render();
    } catch {status(tr("Invalid replay receipt","重播紀錄格式錯誤"),true);}
  });
  root.append(card(tr("Replay receipt","重播紀錄"),muted(tr("Import a JSON receipt generated by the replay command.","匯入 replay 指令產生的 JSON 紀錄。")),file,
    S.capabilities.demo_replay ? button(tr("Run isolated demo replay","執行隔離範例重播"),()=>{
      if (window.confirm(tr("Run the fixed synthetic probe in local Docker?","在本機 Docker 執行固定的合成測試？"))) {
        runJob("replay",{confirmed:true},(result)=>{S.receipt=result;});
      }
    }) : null,
    S.receipt?element("pre",{},JSON.stringify(S.receipt,null,2)):empty(tr("No replay receipt in this session.","此工作階段尚無重播紀錄。"))),
    benchmarkCard());
}

async function loadBenchmark(id) {
  const redraw = () => {
    const pickerFocused = document.activeElement?.id === "benchmark-selection";
    render();
    if (pickerFocused) byId("benchmark-selection")?.focus();
  };
  S.benchmarkId = id;
  S.benchmark = null;
  S.benchmarkLoading = true;
  redraw();
  try {
    const raw = await api("benchmark-receipts/" + encodeURIComponent(id), "GET", undefined, true);
    if (S.benchmarkId === id) S.benchmark = {record:JSON.parse(raw),raw};
  } catch (error) {
    if (S.benchmarkId === id) status(error.message, true);
  } finally {
    if (S.benchmarkId === id) {
      S.benchmarkLoading = false;
      redraw();
    }
  }
}

function benchmarkCard() {
  const title = tr("Benchmarks","基準測試");
  if (!S.benchmarkCatalog) {
    return card(title, button(tr("Load recorded benchmark","載入基準測試結果"), async () => {
      try {
        S.benchmarkCatalog = await api("benchmark-receipts");
        if (S.benchmarkCatalog.length) await loadBenchmark(S.benchmarkCatalog[0].id);
        else render();
      } catch (error) { status(error.message, true); }
    }));
  }
  if (!S.benchmarkCatalog.length) return card(title, empty(tr("No recorded benchmarks.","尚無基準測試紀錄。")));
  const picker = select(tr("Benchmark receipt","基準測試紀錄"), S.benchmarkId,
    S.benchmarkCatalog.map((entry) => [entry.id, tr(entry.label_en, entry.label_zh)]), loadBenchmark);
  picker.id = "benchmark-selection";
  if (S.benchmarkLoading) return card(title, picker,
    element("p", {role:"status"}, tr("Loading benchmark…","正在載入基準測試…")));
  if (!S.benchmark) return card(title, picker,
    button(tr("Retry loading benchmark","重試載入基準測試"), () => loadBenchmark(S.benchmarkId)));
  const {record, raw} = S.benchmark;
  const platform = typeof record.platform === "string" ? record.platform
    : [record.platform?.os, record.platform?.arch || record.platform?.architecture].filter(Boolean).join(" ");
  const outcome = record.evaluation_complete === false ? tr("Incomplete","未完成")
    : record.passed === true ? tr("Passed","通過")
    : record.passed === false ? tr("Failed","未通過")
    : Number.isInteger(record.tests) && Number.isInteger(record.passed) ? `${record.passed} / ${record.tests}` : "";
  const metadata = [
    [tr("Result","結果"), outcome],
    [tr("Platform","平台"), platform],
    [tr("Measured","量測時間"), record.timestamp_utc],
    [tr("Tool version","工具版本"), record.tool_version || record.reference_version],
    [tr("Seed","種子"), record.generator_seed ?? record.seed ?? record.raw?.[0]?.seed_hex],
    [tr("Source commit","來源提交"), record.source_commit],
    [tr("Binary SHA-256","執行檔 SHA-256"), record.binary_sha256],
  ].filter(([, value]) => value !== undefined && value !== null && value !== "")
    .map(([term, value]) => [term, String(value)]);
  const timings = Object.entries(record.summary || {}).filter(([, row]) => Number.isFinite(row?.median_s));
  if (Number.isFinite(record.summary?.median_s)) timings.push([tr("Quickstart","快速驗收"), record.summary]);
  return card(title, picker, metadata.length ? details(metadata) : null,
    timings.length ? table([tr("Case","案例"),tr("Runs","次數"),tr("Median (s)","中位數（秒）"),tr("P95 (s)","P95（秒）")],
      timings.map(([name, row]) => [name, String(row.count), String(row.median_s), String(row.p95_nearest_rank_s)])) : null,
    element("details", {}, element("summary", {}, tr("Raw results","原始結果")), element("pre", {}, raw)),
    button(tr("Download benchmark JSON","下載基準測試 JSON"),
      () => download(S.benchmarkId + ".json", raw, "application/json")));
}
function download(name, data, type) {
  const url=URL.createObjectURL(new Blob([data],{type}));
  const link=element("a",{href:url,download:name});
  document.body.append(link);link.click();link.remove();
  window.setTimeout(()=>URL.revokeObjectURL(url),1000);
}

function downloadDemoSnapshot() {
  if (S.target !== "demo" || S.scan?.scenario_id !== "synthetic-demo") return;
  const findings = S.scan.findings.slice(0, 6);
  const canvas = element("canvas", {width:"1120", height:String(425 + 58 * findings.length)});
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    status(tr("PNG export is unavailable.","無法匯出 PNG。"), true);
    return;
  }
  ctx.fillStyle = "#0c1322";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#79adff";
  ctx.font = "600 20px system-ui";
  ctx.fillText(tr("SYNTHETIC DEMO","合成範例"), 56, 63);
  ctx.fillStyle = "#f0f4fc";
  ctx.font = "650 56px system-ui";
  ctx.fillText("ConfigWitness", 52, 133);
  overviewMetrics().forEach(([label, count], index) => {
    const x = 56 + 256 * index;
    ctx.fillStyle = "#131f34";
    ctx.fillRect(x, 177, 240, 112);
    ctx.fillStyle = "#a7b6cf";
    ctx.font = "19px system-ui";
    ctx.fillText(label, x + 16, 209, 208);
    ctx.fillStyle = "#f0f4fc";
    ctx.font = "650 40px system-ui";
    ctx.fillText(String(count), x + 16, 262, 208);
  });
  ctx.fillStyle = "#79adff";
  ctx.font = "600 24px system-ui";
  const heading = findings.length < S.scan.findings.length
    ? tr("Selected findings","部分診斷") : tr("Findings recorded in this scan","本次掃描的診斷");
  ctx.fillText(heading, 56, 339);
  findings.forEach((finding, index) => {
    const y = 381 + 58 * index;
    ctx.fillStyle = "#f0f4fc";
    ctx.font = "600 19px system-ui";
    ctx.fillText(finding.rule + " · " + finding.rule_id, 56, y, 630);
    ctx.fillStyle = "#a7b6cf";
    ctx.font = "16px system-ui";
    ctx.fillText(finding.status.replaceAll("_", " ") + " · " + source(finding.sources[0]), 56, y + 25, 1008);
  });
  if (!findings.length) {
    ctx.fillStyle = "#a7b6cf";
    ctx.font = "18px system-ui";
    ctx.fillText(tr("No findings in this scan.","本次掃描沒有診斷。"), 56, 383);
  }
  canvas.toBlob((blob) => {
    if (blob) download("configwitness-demo.png", blob, "image/png");
    else status(tr("PNG export is unavailable.","無法匯出 PNG。"), true);
  }, "image/png");
}

async function clearSessionCache() {
  if (S.job || S.requesting) return;
  S.requesting = true;
  try {
    await api("session-cache/clear", "POST", {confirmed:true});
    Object.assign(S, {
      analysis:null, scan:null, graph:null, diff:null, witness:null, repair:null,
      coverage:null, comparison:null, draftResult:null, draftComparison:null,
      receipt:null, finding:"", filePath:"",
    });
    side.hidden = true;
    side.replaceChildren();
    status(tr("Session cache cleared.","已清除工作階段快取。"));
  } catch (error) {
    status(error.message, true);
  } finally {
    S.requesting = false;
    render();
  }
}

function reports() {
  const exportReport=async(format)=>{
    try{
      const endpoint="analyses/"+S.analysis+"/reports";
      const result=await api(format==="json"?endpoint:endpoint+"/"+format, "GET", undefined, format==="json");
      download("configwitness."+format,format==="json"?result:result.content,
        format==="json"?"application/json":"text/"+(format==="sarif"?"plain":"html"));
    }catch(error){status(error.message,true);}
  };
  const language=select(tr("Language","語言"),S.language,[["en","English"],["zh","繁體中文"]],(value)=>{
    S.language=value;localStorage.setItem("cw-language",value);render();
  });
  const theme=select(tr("Theme","主題"),document.documentElement.dataset.theme,
    [["dark",tr("Dark","深色")],["light",tr("Light","淺色")]],(value)=>{
      document.documentElement.dataset.theme=value;localStorage.setItem("cw-theme",value);render();
    });
  const limits = S.capabilities.launch_scan_limits;
  const capabilityRows = [
    [tr("Local workspace","本機工作區"), S.capabilities.workspace],
    [tr("Revision comparison","版本比較"), S.capabilities.diff],
    [tr("Scenario drift comparison","情境漂移比較"), S.capabilities.scenario_comparison],
    [tr("Apply verified repairs","套用已驗證修復"), S.capabilities.repair_apply],
    [tr("Isolated demo replay","隔離範例重播"), S.capabilities.demo_replay],
  ].map(([name, enabled]) => [name, enabled ? tr("Available","可用") : tr("Unavailable in this session","此工作階段無法使用")]);
  const cachePrompt = element("dialog", {class:"card", "aria-labelledby":"cache-clear-heading"});
  cachePrompt.append(
    element("h2", {id:"cache-clear-heading"}, tr("Clear session cache?","要清除工作階段快取嗎？")),
    muted(tr("This removes cached analyses and job results for this session.","這會清除目前工作階段快取的分析與工作結果。")),
    element("div", {class:"filters"},
      button(tr("Cancel","取消"), () => cachePrompt.close(), {autofocus:""}),
      button(tr("Clear cached results","清除快取結果"), () => {
        cachePrompt.close();
        clearSessionCache();
      }, {class:"primary"})));
  root.append(card(tr("Export","匯出"),S.analysis?element("div",{class:"filters"},
    ...["json","html","sarif"].map((format)=>button(format.toUpperCase(),()=>exportReport(format))),
    S.target === "demo" && S.scan?.scenario_id === "synthetic-demo"
      ? button(tr("Download demo PNG","下載範例 PNG"),downloadDemoSnapshot) : null):
    empty(tr("Analyze a workspace first.","請先分析工作區。"))),
    card(tr("Display","顯示設定"),element("div",{class:"filters"},language,theme)),
    limits ? card(tr("Resource limits","資源上限"),details([
      [tr("Launch scenario file limit","啟動情境檔案數"),String(limits.files)],
      [tr("Bytes per file","每檔案位元組數"),String(limits.bytes_per_file)],
      [tr("Directory depth","目錄深度"),String(limits.depth)],
      [tr("Concurrent jobs","同時執行工作數"),String(S.capabilities.active_job_limit)],
      [tr("Standard job timeout (s)","一般工作逾時（秒）"),String(S.capabilities.job_deadline_seconds)],
    ])) : null,
    card(tr("Session cache","工作階段快取"),
      button(tr("Clear session cache","清除工作階段快取"), () => {
        if (!S.job && !S.requesting && !cachePrompt.open) cachePrompt.showModal();
      }), cachePrompt),
    limits ? card(tr("Session capabilities","工作階段功能"),details(capabilityRows)) : null,
    card(tr("Privacy and support","隱私與支援"),
      element("ul", {},
        element("li", {}, tr("Analysis runs locally. Studio connects through a loopback session.",
          "分析在本機執行，Studio 透過本機迴路連線。")),
        element("li", {}, tr("Reports redact sensitive values and preserve setting names and relative source paths.",
          "報告會遮蔽敏感值，並保留設定名稱與來源的相對路徑。")),
        element("li", {}, tr("Analysis results stay in session memory. Language and theme are stored in this browser.",
          "分析結果保留在工作階段記憶體。語言與主題設定儲存在此瀏覽器。"))),
      ...(S.documentation ? [
        element("details", {id:"support-matrix"}, element("summary", {}, tr("Support matrix","支援範圍")),
          element("pre", {}, S.documentation.support_markdown)),
        element("details", {id:"security-model"}, element("summary", {}, tr("Security model","安全模型")),
          element("pre", {}, S.documentation.security_markdown)),
      ] : [button(tr("Load offline documentation","載入離線說明"), async () => {
        try { S.documentation = await api("documentation"); render(); }
        catch (error) { status(error.message, true); }
      })])));
}
byId("analyze").addEventListener("click",()=>analyze());
byId("global-search").addEventListener("input",(event)=>{ S.query=event.target.value; if(S.view!=="config") S.view="config"; render(); });
async function start() {
  render();
  if (!session) return status(tr("Open the session URL printed by the CLI to connect.","請開啟 CLI 顯示的工作階段網址。"),true);
  try{
    S.capabilities=await api("capabilities");
    if(S.capabilities.workspace) byId("workspace").append(element("option",{value:"local"},"Local workspace"));
    await analyze();
  }catch(error){status(error.message,true);}
}
start();
