"use strict";

const assert = require("node:assert/strict");
const {execFile} = require("node:child_process");
const fs = require("node:fs/promises");
const path = require("node:path");
const {setTimeout: delay} = require("node:timers/promises");
const {promisify} = require("node:util");
const vscode = require("vscode");
const runCommand = promisify(execFile);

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
  const nativeDialogs = process.env.CW_VSCODE_NATIVE_DIALOGS;
  const answerFileDialog = nativeDialogs === "macos" ? answerMacFile : answerNativeFile;
  const finish = (command, description) => nativeDialogs === "macos"
    ? withDeadline(command, description).catch(async (error) => {
      await captureMacDialog();
      throw error;
    })
    : command;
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
    if (nativeDialogs && (fileName || label === "Select rules")) {
      await answerFileDialog(label, value, key);
      return;
    }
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
    await finish(cancelled, "cancelled witness command");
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
    await finish(witness, "witness command after native input");
    const witnessReport = JSON.parse(vscode.window.activeTextEditor.document.getText());
    const query = witnessReport.queries.find(({rule_id}) => rule_id === "published-port");
    assert.equal(query.status, "sat");
    assert.equal(query.witnesses[0].assignment[0].value.value.value, "8180");
    if (nativeDialogs) {
      const exported = path.join(workspace, "native-witness-result.json");
      const save = vscode.commands.executeCommand("workbench.action.files.saveAs");
      await answerFileDialog("Save As", exported, "Enter");
      await finish(save, "native Save As command");
      const content = await waitFor(
        async () => {
          try {
            return await fs.readFile(exported, "utf8");
          } catch (error) {
            if (error.code !== "ENOENT") throw error;
            return null;
          }
        },
        "native Save As output",
      ).catch((error) => {
        const saved = vscode.window.activeTextEditor.document.uri;
        throw new Error(`${error.message}; active document after Save As: ${saved.toString()}`);
      });
      assert.deepEqual(JSON.parse(content), witnessReport);
      if (nativeDialogs === "macos") {
        const saved = vscode.window.activeTextEditor.document.uri;
        assert.equal(saved.scheme, "file", "The native panel must save the witness document");
        assert.equal(await fs.realpath(saved.fsPath), await fs.realpath(exported),
          "The native panel must save under the requested name and workspace");
      }
    }

    const before = await fs.readFile(sampleUri.fsPath);
    const repair = vscode.commands.executeCommand("configwitness.repair");
    await answer("Select rules", ruleFile);
    await answer("Select repair domain", repairDomain);
    await answer("Finding or rule identifier", "published-port");
    await answer("Allowed file relative to the workspace");
    await finish(repair, "repair command after native input");
    const preview = vscode.window.activeTextEditor.document;
    assert.equal(preview.languageId, "diff");
    assert.match(preview.getText(), /^\+HOST_PORT=9080\r?$/m);
    assert.deepEqual(await fs.readFile(sampleUri.fsPath), before);
    if (nativeDialogs) {
      console.log(`ConfigWitness native ${nativeDialogs === "macos" ? "macOS" : "Linux"} file dialogs passed.`);
    }
  } finally {
    socket.close();
  }
}

async function answerNativeFile(label, value, key) {
  const xdo = (...args) => runCommand("xdotool", args, {timeout: 2500});
  const title = label === "Save As" ? "^(Save As|Save File|Save)$" : `^(Open File|Open|Select File|${label})$`;
  const windows = async () => (await xdo("search", "--onlyvisible", "--name", title)
    .catch(() => ({stdout: ""}))).stdout.trim().split(/\s+/);
  const id = await waitFor(async () => {
    return (await windows()).at(-1);
  }, `native X11 file dialog for ${label}`);
  await xdo("windowactivate", "--sync", id);
  if (value) {
    if (label === "Save As") {
      // The GTK name field initially selects only the stem, so select the extension too.
      await xdo("key", "--clearmodifiers", "ctrl+a");
      await xdo("type", "--clearmodifiers", "--", path.basename(value));
    } else {
      await xdo("key", "--clearmodifiers", "slash");
      await delay(250);
      await xdo("type", "--clearmodifiers", "--", value.slice(1));
    }
    const {stdout} = await xdo("getwindowgeometry", "--shell", id);
    const size = (name) => Number(stdout.match(new RegExp(`^${name}=(\\d+)$`, "m"))?.[1]);
    const width = size("WIDTH");
    const height = size("HEIGHT");
    assert.ok(width >= 400 && height >= 240, "Expected a visible GTK chooser");
    // In the pinned GTK chooser the affirmative button is at the bottom right.
    // Return can leave the location entry active instead of pressing the button.
    await xdo("mousemove", "--window", id, String(width - 48), String(height - 24), "click", "1");
  } else {
    await xdo("key", "--clearmodifiers", key === "Enter" ? "Return" : "Escape");
  }
  try {
    await waitFor(async () => !(await windows()).includes(id), `closing native X11 file dialog for ${label}`);
  } catch (error) {
    if (process.env.RUNNER_TEMP) {
      await runCommand("xwd", ["-silent", "-root", "-out", path.join(process.env.RUNNER_TEMP, "native-dialog.xwd")],
        {timeout: 2500}).catch(() => {});
    }
    throw error;
  }
}

async function answerMacFile(label, value, key) {
  const script = path.join(__dirname, "macos_file_dialog.applescript");
  const control = (action, argument = "") =>
    runCommand("/usr/bin/osascript", [script, action, argument], {timeout: 7000});
  const capture = path.join(process.env.RUNNER_TEMP, "native-macos-controls.png");
  const trace = (message) => fs.appendFile(process.env.CW_VSCODE_NATIVE_TRACE, `${message}\n`);
  async function inspectScreen(...args) {
    await runCommand("/usr/sbin/screencapture", ["-x", capture], {timeout: 4000});
    try {
      const result = await runCommand(process.env.CW_VSCODE_MACOS_DIALOG_HELPER, [capture, ...args],
        {timeout: 7000});
      return result.stdout.trim();
    } finally {
      await fs.unlink(capture);
    }
  }
  try {
    await trace(`Waiting for native macOS panel for ${label}`);
    await waitFor(async () => {
      const result = await control("probe");
      return result.stdout.trim() === "native-dialog";
    }, `native macOS file dialog for ${label}`);
    if (key === "Escape") {
      // The isolated runner may show its own consent prompt over the first panel.
      if (process.arch !== "x64") await trace(`macOS permission prompt: ${await inspectScreen()}`);
      await delay(300);
      await control("cancel");
      await waitFor(async () => (await control("probe")).stdout.trim() !== "native-dialog",
        `native macOS cancel to dismiss ${label}`);
    } else {
      const save = label === "Save As";
      if (!save && process.arch !== "x64") {
        // The previous Open panel may still be visible while VS Code opens its successor.
        await waitFor(async () => await inspectScreen(label) === "expected-open-panel",
          `native macOS Open button for ${label}`);
      }
      // The pinned Intel runner's Save panel retains the hidden JSON suffix.
      const target = save && process.arch === "x64" ? value.slice(0, -path.extname(value).length) : value;
      const select = async () => {
        const result = await control(save ? "save" : "open", target);
        if (result.stdout.trim() !== "applied-native-keystroke") throw new Error(result.stdout.trim());
        await delay(500);
        await control("confirm");
      };
      await select();
      if (label === "Select finite domain" || label === "Select repair domain") {
        // A domain selection ends the native panel sequence. A still-visible panel
        // can receive the same file path again without affecting the next editor input.
        await delay(800);
        if ((await control("probe")).stdout.trim() === "native-dialog") {
          await trace(`Native macOS panel remained open for ${label}; selecting the same file again`);
          await select();
        }
        await waitFor(async () => (await control("probe")).stdout.trim() !== "native-dialog",
          `native macOS panel to close for ${label}`);
      }
    }
    await trace(`Native macOS input sent for ${label}`);
  } catch (error) {
    await captureMacDialog();
    throw new Error(`UI smoke: macOS ${label}: ${error.stderr || error.message}`);
  }
}

async function captureMacDialog() {
  await runCommand("/usr/sbin/screencapture", [
    "-x", path.join(process.env.RUNNER_TEMP, "native-dialog-macos.png"),
  ], {timeout: 4000}).catch(() => {});
}

async function withDeadline(command, description) {
  let timer;
  try {
    return await Promise.race([command, new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(`UI smoke: timed out waiting for ${description}`)), 8000);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

module.exports = {runEditorCommands};
