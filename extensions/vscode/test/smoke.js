
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const vscode = require("vscode");
const {runEditorCommands} = require("./editor_commands");

async function hoverText(uri, position) {
  const results = await vscode.commands.executeCommand("vscode.executeHoverProvider", uri, position);
  return results.flatMap((hover) => hover.contents)
    .map((content) => typeof content === "string" ? content : content.value)
    .join("\n").replaceAll("\\_", "_");
}

exports.run = async function run() {
  assert.equal(vscode.workspace.isTrusted, true, "The synthetic development fixture must be trusted");
  const extension = vscode.extensions.getExtension("configwitness-dev.configwitness");
  assert.ok(extension, "ConfigWitness is visible to the extension host");
  await extension.activate();
  await vscode.commands.executeCommand("configwitness.scan");
  const findings = vscode.languages.getDiagnostics().flatMap(([, items]) => items);
  assert.ok(findings.some((item) => item.source === "ConfigWitness" && item.code === "CW002"),
    "The real CLI fixture reports a Pydantic default error in Problems");
  if (process.env.CW_VSCODE_SMOKE_WORKSPACE) {
    assert.ok(findings.some((item) => item.source === "ConfigWitness" && item.code === "CW005"),
      "The workspace rule reports a source-backed service port error in Problems");
  }

  const [folder] = vscode.workspace.workspaceFolders;
  if (process.env.CW_VSCODE_SMOKE_WORKSPACE) {
    const settings = vscode.workspace.getConfiguration("configwitness", folder.uri);
    const target = vscode.ConfigurationTarget.Workspace;
    const hasCustomFinding = () => vscode.languages.getDiagnostics().some(([, items]) =>
      items.some((item) => item.source === "ConfigWitness" && item.code === "CW005"));
    async function expectCustomFinding(expected, message) {
      // Saving workspace settings may schedule a replacement scan while this command runs.
      const deadline = Date.now() + 6000;
      while (hasCustomFinding() !== expected && Date.now() < deadline) {
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      assert.equal(hasCustomFinding(), expected, message);
    }
    await settings.update("rulesPath", "", target);
    await vscode.commands.executeCommand("configwitness.scan");
    await expectCustomFinding(false, "An empty setting preserves the plain scan");
    await settings.update("rulesPath", "../outside.rules.json", target);
    await vscode.commands.executeCommand("configwitness.scan");
    assert.equal(hasCustomFinding(), false, "A rule outside the workspace is refused");
    await settings.update("rulesPath", "ide.rules.json", target);
    await vscode.commands.executeCommand("configwitness.scan");
    await expectCustomFinding(true, "Restoring a workspace rule makes its finding visible");
  }
  const composeUri = vscode.Uri.joinPath(folder.uri, "compose.yaml");
  const compose = await vscode.workspace.openTextDocument(composeUri);
  const offset = compose.getText().indexOf("HOST_PORT");
  assert.ok(offset >= 0, "The Compose fixture interpolates HOST_PORT");
  const position = compose.positionAt(offset + 1);
  assert.match(await hoverText(composeUri, position), /host_interpolation:workspace[^\n]*8080/);

  const sampleUri = vscode.Uri.joinPath(folder.uri, ".env.example");
  const sample = await vscode.workspace.openTextDocument(sampleUri);
  const original = "HOST_PORT=8080";
  const replacement = "HOST_PORT=8180";
  const sampleOffset = sample.getText().indexOf(original);
  assert.ok(sampleOffset >= 0, "The dotenv source declares HOST_PORT");
  const start = sample.positionAt(sampleOffset);
  const range = new vscode.Range(start, sample.positionAt(sampleOffset + original.length));
  const definitions = await vscode.commands.executeCommand("vscode.executeDefinitionProvider", composeUri, position);
  assert.ok(definitions.some((definition) => {
    const uri = definition.targetUri ?? definition.uri;
    const target = definition.targetSelectionRange ?? definition.range;
    return uri.toString() === sampleUri.toString() && target.start.line === start.line;
  }), "Go to Definition finds the original dotenv assignment");

  if (process.env.CW_VSCODE_SMOKE_WORKSPACE) {
    assert.equal(folder.uri.toString(), vscode.Uri.file(process.env.CW_VSCODE_SMOKE_WORKSPACE).toString());
    assert.equal(folder.name, "configwitness-smoke-workspace");
    const edit = new vscode.WorkspaceEdit();
    edit.replace(sampleUri, range, replacement);
    assert.ok(await vscode.workspace.applyEdit(edit));
    assert.ok(await sample.save());
    const deadline = Date.now() + 10000;
    let hover;
    do {
      hover = await hoverText(composeUri, position);
      if (hover.includes("8180")) break;
      await new Promise((resolve) => setTimeout(resolve, 150));
    } while (Date.now() < deadline);
    assert.match(hover, /host_interpolation:workspace[^\n]*8180/, "Saving a source refreshes the hover");
    assert.doesNotMatch(hover, /host_interpolation:workspace[^\n]*8080/);
    console.log("ConfigWitness save refresh passed.");
    try {
      await runEditorCommands(folder.uri.fsPath, sampleUri);
    } catch (error) {
      if (process.env.CW_VSCODE_NATIVE_TRACE) {
        await fs.appendFile(process.env.CW_VSCODE_NATIVE_TRACE, `${error.stack ?? error}\n`);
      }
      throw error;
    }
    console.log("ConfigWitness editor commands passed.");
  }
  console.log("ConfigWitness extension smoke passed.");
};
