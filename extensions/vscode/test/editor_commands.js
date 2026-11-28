"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const {setTimeout: delay} = require("node:timers/promises");
const vscode = require("vscode");

async function waitFor(read, description) {
  const deadline = Date.now() + 8000;
  do {
    const value = await read();
    if (value) return value;
    await delay(50);
  } while (Date.now() < deadline);
  throw new Error("UI smoke: timed out waiting for " + description);
}

async function runEditorCommands(workspace, sampleUri, expected = null) {
  const portFile = path.join(process.env.CW_VSCODE_SMOKE_PROFILE, "DevToolsActivePort");
  const port = (await fs.readFile(portFile, "utf8")).split(/\r?\n/)[0];
  assert.match(port, /^\d+$/);
  const origin = `http://127.0.0.1:${port}`;
  const response = await fetch(origin + "/json/list");
  const pages = await response.json();
  const page = pages.find((item) => item.type === "page" && item.url.includes("workbench"));
  assert.ok(page, "The isolated editor exposes a workbench renderer");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, {once: true});
    socket.addEventListener("error", reject, {once: true});
  });
  let id = 0;

  async function send(method, params) {
    const requestId = ++id;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        socket.removeEventListener("message", receive);
        reject(new Error("UI smoke: no response for " + method));
      }, 5000);
      function receive(event) {
        const response = JSON.parse(event.data);
        if (response.id !== requestId) return;
        socket.removeEventListener("message", receive);
        clearTimeout(timer);
        if (response.error) reject(new Error(response.error.message));
        else resolve(response.result);
      }
      socket.addEventListener("message", receive);
      socket.send(JSON.stringify({id: requestId, method, params}));
    });
  }

  async function answer(label, value, key = "Enter") {
    const fileName = typeof value === "string" && path.isAbsolute(value) ? path.basename(value) : null;
    await waitFor(async () => {
      const {result} = await send("Runtime.evaluate", {returnByValue: true, expression: `(() => {
        const input = document.activeElement;
        const widget = input.closest('.quick-input-widget');
        if (!(input instanceof HTMLInputElement) || !widget || !widget.getClientRects().length) return false;
        const labels = [...widget.querySelectorAll('[aria-label], [title]')]
          .flatMap(node => [node.getAttribute('aria-label'), node.getAttribute('title')]);
        if (!widget.innerText.includes(${JSON.stringify(label)}) && !labels.includes(${JSON.stringify(label)})) return false;
        if (${Boolean(fileName)} && !widget.querySelector('.monaco-list-row')) return false;
        if (${value !== undefined}) input.select();
        return true;
      })()`});
      return result.value;
    }, label);
    if (value !== undefined) await send("Input.insertText", {text: value});
    if (fileName) {
      await waitFor(async () => {
        const {result} = await send("Runtime.evaluate", {returnByValue: true, expression: `(() => {
          const input = document.activeElement;
          const widget = input.closest('.quick-input-widget');
          if (!widget || !input.value?.endsWith(${JSON.stringify(fileName)})) return false;
          const active = input.getAttribute('aria-activedescendant');
          const row = (active && document.getElementById(active)) || widget.querySelector('.monaco-list-row.focused');
          return Boolean(row && row.textContent.trim() === ${JSON.stringify(fileName)});
        })()`});
        return result.value;
      }, `file picker selection for ${fileName}`);
    }
    const keystroke = {key, code: key, windowsVirtualKeyCode: key === "Enter" ? 13 : 27};
    await send("Input.dispatchKeyEvent", {type: "keyDown", ...keystroke});
    await send("Input.dispatchKeyEvent", {type: "keyUp", ...keystroke});
  }

  try {
    const diff = vscode.commands.executeCommand("configwitness.diff");
    await answer("Base revision");
    await answer("Head revision");
    await diff;
    const diffDocument = vscode.window.activeTextEditor.document;
    const diffReport = JSON.parse(diffDocument.getText());
    assert.match(diffReport.schema_version, /diff/);
    if (expected) {
      assert.deepEqual(diffReport, expected.diff, "The editor and CLI report the same Git findings");
      const before = await fs.readFile(sampleUri.fsPath);
      const repair = vscode.commands.executeCommand("configwitness.repair");
      await answer("Select rules", path.join(workspace, "rules.json"));
      await answer("Select repair domain", path.join(workspace, "domain.json"));
      await answer("Finding or rule identifier", "cache-or-fallback");
      await answer("Allowed file relative to the workspace");
      await repair;
      const preview = vscode.window.activeTextEditor.document;
      assert.equal(preview.languageId, "diff");
      assert.equal(preview.getText().replaceAll("\r\n", "\n"), expected.patch);
      assert.deepEqual(await fs.readFile(sampleUri.fsPath), before);
      return;
    }
    const portChange = diffReport.keys.find(({key}) =>
      key.scope === "host_interpolation" && key.owner === "workspace" && key.name === "HOST_PORT");
    assert.equal(portChange.effective, "changed");
    assert.equal(portChange.base_value.value.value, "8081");
    assert.equal(portChange.head_value.value.value, "8080");
    assert.ok(diffReport.findings.some(({transition, head}) =>
      transition === "new" && head?.rule_id === "ide-api-port" && head.sources.length > 0),
    "The Git comparison applies the same configured workspace rule");

    const cancelled = vscode.commands.executeCommand("configwitness.witness");
    await answer("Select rules", undefined, "Escape");
    await cancelled;
    assert.equal(vscode.window.activeTextEditor.document, diffDocument);

    const ruleFile = path.join(workspace, "repair.rules.json");
    const repairDomain = path.join(workspace, "repair.domain.json");
    const witnessDomain = path.join(workspace, "witness-smoke.domain.json");
    const domain = JSON.parse(await fs.readFile(repairDomain, "utf8"));
    domain.variables[0].key = {scope: "service", owner: "api", name: "PORT"};
    domain.variables[0].values[0].value.value = "8180";
    await fs.writeFile(witnessDomain, JSON.stringify(domain), {flag: "wx"});

    const witness = vscode.commands.executeCommand("configwitness.witness");
    await answer("Select rules", ruleFile);
    await answer("Select finite domain", witnessDomain);
    await witness;
    const witnessReport = JSON.parse(vscode.window.activeTextEditor.document.getText());
    const query = witnessReport.queries.find(({rule_id}) => rule_id === "published-port");
    assert.equal(query.status, "sat");
    assert.equal(query.witnesses[0].assignment[0].value.value.value, "8180");

    const before = await fs.readFile(sampleUri.fsPath);
    const repair = vscode.commands.executeCommand("configwitness.repair");
    await answer("Select rules", ruleFile);
    await answer("Select repair domain", repairDomain);
    await answer("Finding or rule identifier", "published-port");
    await answer("Allowed file relative to the workspace");
    await repair;
    const preview = vscode.window.activeTextEditor.document;
    assert.equal(preview.languageId, "diff");
    assert.match(preview.getText(), /^\+HOST_PORT=9080\r?$/m);
    assert.deepEqual(await fs.readFile(sampleUri.fsPath), before);
  } finally {
    socket.close();
  }
}

module.exports = {runEditorCommands};
