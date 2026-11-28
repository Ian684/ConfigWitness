
"use strict";
const assert = require("node:assert/strict");
const vscode = require("vscode");

exports.run = async function run() {
  assert.equal(vscode.workspace.isTrusted, true, "The synthetic development fixture must be trusted");
  const extension = vscode.extensions.getExtension("configwitness-dev.configwitness");
  assert.ok(extension, "ConfigWitness is visible to the extension host");
  await extension.activate();
  await vscode.commands.executeCommand("configwitness.scan");
  const findings = vscode.languages.getDiagnostics().flatMap(([, items]) => items);
  assert.ok(findings.some((item) => item.source === "ConfigWitness" && item.code === "CW002"),
    "The real CLI fixture reports a Pydantic default error in Problems");
  console.log("ConfigWitness extension smoke passed.");
};
