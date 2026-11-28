
"use strict";

const vscode = require("vscode");
const path = require("node:path");
const os = require("node:os");
const fs = require("node:fs/promises");
const {execFile} = require("node:child_process");
const {promisify} = require("node:util");
const exec = promisify(execFile);
const areas = ["dotenv", "dockerfile", "dockercompose", "python", "json", "yaml", "toml"].map((language)=>({scheme:"file",language}));

function contained(root, candidate) {
  const relative = path.relative(root,candidate);
  return relative === "" || (!path.isAbsolute(relative) && relative !== ".." && !relative.startsWith(".."+path.sep));
}
function sourceLocation(folder, span) {
  if (!span || typeof span.path !== "string" || !Number.isInteger(span.line) || span.line < 1 ||
      path.isAbsolute(span.path) || span.path.split("/").some((part)=>part===".."||part==="."||part==="")) return null;
  const file = path.resolve(folder.uri.fsPath, span.path);
  if (!contained(folder.uri.fsPath,file)) return null;
  return new vscode.Location(vscode.Uri.file(file), new vscode.Position(span.line-1,0));
}
async function binaryFor(folder) {
  const configured = vscode.workspace.getConfiguration("configwitness").get("binaryPath");
  const name = process.platform === "win32" ? "configwitness.exe" : "configwitness";
  if (configured && !path.isAbsolute(configured)) throw new Error("The CLI setting must be an absolute path.");
  const candidates = configured ? [configured] :
    (process.env.PATH || "").split(path.delimiter).filter(path.isAbsolute).map((dir)=>path.join(dir,name));
  const root = await fs.realpath(folder.uri.fsPath);
  for (const candidate of candidates) {
    try {
      const executable = await fs.realpath(candidate);
      if (!contained(root,executable) && (await fs.stat(executable)).isFile()) return executable;
    } catch { /* The selected entry may not exist. */ }
  }
  throw new Error("Install the CLI or set ConfigWitness: Binary Path.");
}
async function workspaceRules(folder) {
  const configured = vscode.workspace.getConfiguration("configwitness", folder.uri).get("rulesPath");
  if (!configured) return [];
  try {
    const root = await fs.realpath(folder.uri.fsPath);
    const candidate = path.resolve(root, configured);
    if (!path.isAbsolute(configured) && contained(root, candidate)) {
      const file = await fs.realpath(candidate);
      if (contained(root, file) && (await fs.stat(file)).isFile()) return ["--rules", file];
    }
  } catch { /* Invalid or unavailable rule files share the same setting error. */ }
  throw new Error("ConfigWitness: Rules Path must identify a rule file inside the workspace.");
}
async function execute(folder,args,signal) {
  if (!vscode.workspace.isTrusted || folder.uri.scheme!=="file") throw new Error("Select a trusted local workspace.");
  const binary = await binaryFor(folder);
  const env = {};
  for (const key of ["PATH","Path","SystemRoot","WINDIR"]) if (process.env[key]) env[key] = process.env[key];
  try {
    const result = await exec(binary,args,{cwd:os.homedir(),env,signal,timeout:25000,windowsHide:true,maxBuffer:8*1024*1024});
    return JSON.parse(result.stdout);
  } catch (error) {
    if (error.name === "AbortError") throw error;
    throw new Error("ConfigWitness did not return an analysis for the selected inputs.");
  }
}
function shown(value) {
  return value.state==="known"?JSON.stringify(value.value.value):value.state;
}
function severity(finding) {
  if (finding.status==="inconclusive" || finding.status==="candidate") return vscode.DiagnosticSeverity.Information;
  if (finding.severity==="error") return vscode.DiagnosticSeverity.Error;
  if (finding.severity==="warning") return vscode.DiagnosticSeverity.Warning;
  return vscode.DiagnosticSeverity.Hint;
}
function activate(context) {
  const scanned=new Map(), running=new Map(), timers=new Map();
  const diagnostics=vscode.languages.createDiagnosticCollection("ConfigWitness");
  context.subscriptions.push(diagnostics,{dispose(){
    for(const timer of timers.values())clearTimeout(timer);
    for(const controller of running.values())controller.abort();
  }});

  async function selected() {
    if (!vscode.workspace.isTrusted) throw new Error("Trust the workspace before using ConfigWitness.");
    const document=vscode.window.activeTextEditor?.document;
    const folder=document?vscode.workspace.getWorkspaceFolder(document.uri):undefined;
    if(folder)return folder;
    const folders=(vscode.workspace.workspaceFolders||[]).filter((folder)=>folder.uri.scheme==="file");
    if(folders.length===1)return folders[0];
    return (await vscode.window.showQuickPick(folders.map((folder)=>({label:folder.name,description:folder.uri.fsPath,folder})),
      {placeHolder:"Select a local workspace"}))?.folder;
  }
  async function scan(folder) {
    const id=folder.uri.toString();
    running.get(id)?.abort();
    const controller = new AbortController();
    running.set(id,controller);
    try {
      const rules = await workspaceRules(folder);
      if (controller.signal.aborted) return;
      const report=await execute(folder,["scan",folder.uri.fsPath,"--format","json","--fail-on","never",...rules],controller.signal);
      if (running.get(id)!==controller) return;
      scanned.set(id,report);
      diagnostics.clear();
      const grouped = new Map();
      for (const f of vscode.workspace.workspaceFolders || []) {
        for(const finding of scanned.get(f.uri.toString())?.findings || []) {
          for (const span of finding.sources) {
            const location=sourceLocation(f,span);
            if (!location) continue;
            const position=location.range.start;
            const diagnostic=new vscode.Diagnostic(new vscode.Range(position.line,0,position.line,1),finding.message,severity(finding));
            diagnostic.source="ConfigWitness";
            diagnostic.code=finding.rule;
            const uri=location.uri.toString();
            if(!grouped.has(uri))grouped.set(uri,[location.uri,[]]);
            grouped.get(uri)[1].push(diagnostic);
          }
        }
      }
      diagnostics.set([...grouped.values()]);
    } finally {
      if(running.get(id)===controller)running.delete(id);
    }
  }
  function guarded(name, operation) {
    context.subscriptions.push(vscode.commands.registerCommand("configwitness."+name,async()=>{
      try { const folder=await selected(); if(folder)await operation(folder); }
      catch(error){if(error.name!=="AbortError")vscode.window.showErrorMessage(error.message);}
    }));
  }
  async function display(content,language="json") {
    const document=await vscode.workspace.openTextDocument({language,content:language==="json"?JSON.stringify(content,null,2):content});
    await vscode.window.showTextDocument(document,{preview:true});
  }
  async function chooseFile(label, folder) {
    return (await vscode.window.showOpenDialog({canSelectFiles:true,canSelectMany:false,openLabel:label,
      defaultUri:folder.uri,filters:{"JSON files":["json"]}}))?.[0]?.fsPath;
  }
  guarded("scan",scan);
  guarded("diff",async(folder)=>{
    const message=(value)=>/^[A-Za-z0-9][A-Za-z0-9_./~^{}@+\-]{0,255}$/.test(value)?null:"Enter a Git commit or revision.";
    const base=await vscode.window.showInputBox({prompt:"Base revision",value:"HEAD~1",validateInput:message});
    if(!base)return;
    const head=await vscode.window.showInputBox({prompt:"Head revision",value:"HEAD",validateInput:message});
    if(!head)return;
    const rules = await workspaceRules(folder);
    await display(await execute(folder,["diff",base,head,"--root",folder.uri.fsPath,"--fail-on","never",...rules]));
  });
  guarded("witness",async(folder)=>{
    const rules=await chooseFile("Select rules", folder);
    if(!rules)return;
    const domain=await chooseFile("Select finite domain", folder);
    if(!domain)return;
    await display(await execute(folder,["counterexamples","--root",folder.uri.fsPath,"--rules",rules,"--domain",domain]));
  });
  guarded("repair",async(folder)=>{
    const rules=await chooseFile("Select rules", folder);
    if(!rules)return;
    const domain=await chooseFile("Select repair domain", folder);
    if(!domain)return;
    const finding=await vscode.window.showInputBox({prompt:"Finding or rule identifier"});
    if(!finding)return;
    const allowed=await vscode.window.showInputBox({prompt:"Allowed file relative to the workspace",value:".env.example"});
    if(!allowed)return;
    const report=await execute(folder,["repair","--root",folder.uri.fsPath,"--rules",rules,"--domain",domain,"--finding",finding,"--allow",allowed]);
    if(report.candidates.length)await display(report.candidates[0].patch,"diff");
    else await display(report);
  });
  function match(document, position) {
    if (!vscode.workspace.isTrusted) return [];
    const folder=vscode.workspace.getWorkspaceFolder(document.uri);
    const range=document.getWordRangeAtPosition(position,/[A-Za-z_][A-Za-z0-9_]*/);
    if (!folder || !range) return [];
    const name=document.getText(range);
    return (scanned.get(folder.uri.toString())?.values||[]).filter((entry)=>entry.key.name===name)
      .map((entry)=>({folder,entry}));
  }
  context.subscriptions.push(vscode.languages.registerHoverProvider(areas,{
    provideHover(document,position) {
      const entries=match(document,position).slice(0,12);
      if(!entries.length)return null;
      const text=new vscode.MarkdownString();
      text.appendText(entries.map(({entry})=>entry.key.scope+":"+entry.key.owner+" · "+shown(entry.value)).join("\n"));
      return new vscode.Hover(text);
    }
  }),vscode.languages.registerDefinitionProvider(areas,{
    provideDefinition(document,position) {
      return match(document,position).flatMap(({folder,entry})=>
        entry.candidates.map((candidate)=>sourceLocation(folder,candidate.definition.source)).filter(Boolean));
    }
  }),vscode.workspace.onDidSaveTextDocument((document)=>{
    if(!vscode.workspace.isTrusted)return;
    const folder=vscode.workspace.getWorkspaceFolder(document.uri);
    if(!folder)return;
    const id=folder.uri.toString();
    if(!scanned.has(id))return;
    clearTimeout(timers.get(id));
    timers.set(id,setTimeout(()=>{timers.delete(id);scan(folder).catch(()=>{});},400));
  }));
}
module.exports={activate};
