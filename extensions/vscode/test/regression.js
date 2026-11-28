"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const vscode = require("vscode");
const {runEditorCommands} = require("./editor_commands");

exports.run = async function run() {
  const expected = JSON.parse(await fs.readFile(process.env.CW_VSCODE_REGRESSION, "utf8"));
  const [folder] = vscode.workspace.workspaceFolders;
  const extension = vscode.extensions.getExtension("configwitness-dev.configwitness");
  assert.ok(extension && vscode.workspace.isTrusted);
  await extension.activate();
  await vscode.commands.executeCommand("configwitness.scan");
  const composeUri = vscode.Uri.joinPath(folder.uri, "compose.yaml");
  const compose = await vscode.workspace.openTextDocument(composeUri);
  const offset = compose.getText().indexOf("${CACHE_ENABLED}");
  assert.ok(offset >= 0);
  const position = compose.positionAt(offset + 2);
  const diagnostics = vscode.languages.getDiagnostics(composeUri);
  assert.ok(diagnostics.some((item) => item.source === "ConfigWitness" &&
    item.code === "CW006" && item.range.start.line === position.line));
  const hover = await vscode.commands.executeCommand("vscode.executeHoverProvider", composeUri, position);
  const text = hover.flatMap(({contents}) => contents)
    .map((entry) => typeof entry === "string" ? entry : entry.value).join("\n").replaceAll("\\_", "_");
  assert.match(text, /host_interpolation:workspace[^\n]*"0"/);
  assert.match(text, /service:api[^\n]*"0"/);
  const sampleUri = vscode.Uri.joinPath(folder.uri, ".env.example");
  const sources = await vscode.commands.executeCommand("vscode.executeDefinitionProvider", composeUri, position);
  assert.ok(sources.some((item) => (item.targetUri ?? item.uri).toString() === sampleUri.toString()));
  await runEditorCommands(folder.uri.fsPath, sampleUri, expected);
  console.log("ConfigWitness guarded regression matched the CLI in VS Code.");
};
