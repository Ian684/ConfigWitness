#!/usr/bin/env python3
"""Exercise the ConfigWitness extension and a native CLI in VS Code."""

import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE_EXTENSION = ROOT / "extensions" / "vscode"


def launch_editor(code, binary, extension, workspace, temporary, rules, test_name, messages,
                  expected=None, *, native_dialogs=None):
    profile = temporary / "profile"
    settings = profile / "User" / "settings.json"
    settings.parent.mkdir(parents=True)
    settings.write_text(json.dumps({
        "configwitness.binaryPath": str(binary),
        "configwitness.rulesPath": rules,
        "chat.disableAIFeatures": True,
        "chat.agentHost.enabled": False,
        "files.simpleDialog.enable": native_dialogs is None,
        "update.mode": "none",
    }), encoding="utf-8")
    env = dict(os.environ, CW_VSCODE_SMOKE_WORKSPACE=str(workspace), CW_VSCODE_SMOKE_PROFILE=str(profile))
    if native_dialogs:
        env["CW_VSCODE_NATIVE_DIALOGS"] = native_dialogs
    trace = temporary / "native-dialog-trace.log"
    if native_dialogs == "macos":
        env["CW_VSCODE_NATIVE_TRACE"] = str(trace)
    if native_dialogs == "linux":
        env["GTK_USE_PORTAL"] = "0"
    if expected is not None:
        report = temporary / "expected.json"
        report.write_text(json.dumps(expected), encoding="utf-8")
        env["CW_VSCODE_REGRESSION"] = str(report)
    # A terminal already running inside VS Code can otherwise forward to its own server.
    env.pop("VSCODE_IPC_HOOK_CLI", None)
    command = [
        str(code), "--verbose", "--remote-debugging-port=0", "--remote-debugging-address=127.0.0.1",
        "--disable-extensions", "--disable-workspace-trust",
        "--skip-welcome", "--disable-telemetry", f"--user-data-dir={profile}",
        f"--extensions-dir={temporary / 'extensions'}", f"--extensionDevelopmentPath={extension}",
        f"--extensionTestsPath={SOURCE_EXTENSION / 'test' / test_name}", str(workspace),
    ]
    try:
        result = subprocess.run(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                timeout=90, encoding="utf-8", errors="replace", check=False)
    except subprocess.TimeoutExpired as error:
        lines = (error.stdout or b"").decode("utf-8", errors="replace").splitlines()
        details = trace.read_text(encoding="utf-8").splitlines() if trace.is_file() else []
        raise SystemExit("VS Code extension host reached its timeout\n" + "\n".join(details + lines[-12:])) from None
    if result.returncode or any(message not in result.stdout for message in messages):
        lines = result.stdout.splitlines()
        error = next((index for index, line in enumerate(lines)
                      if any(tag in line for tag in ("AssertionError", "UI smoke: timed out", "UI smoke: macOS "))), None)
        context = lines[error:error + 12] if error is not None else lines[-40:]
        progress = trace.read_text(encoding="utf-8").splitlines() if trace.is_file() else []
        raise SystemExit(f"VS Code extension host exited {result.returncode}\n" + "\n".join(progress + context))
    print("\n".join(messages))


def verify_guarded_regression(code, binary, extension, workspace, diff, patch):
    with tempfile.TemporaryDirectory(prefix="configwitness-vscode-regression-") as directory:
        launch_editor(code, binary, extension, workspace, Path(directory), "rules.json", "regression.js",
                      ("ConfigWitness guarded regression matched the CLI in VS Code.",),
                      {"diff": diff, "patch": patch})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--code", type=Path, required=True, help="VS Code executable")
    parser.add_argument("--binary", type=Path, required=True, help="Native ConfigWitness CLI")
    parser.add_argument("--extension", type=Path, default=SOURCE_EXTENSION,
                        help="Extension directory, including one installed from a VSIX")
    native = parser.add_mutually_exclusive_group()
    native.add_argument("--native-linux-dialogs", action="store_true",
                        help="Use Linux X11 native file dialogs with xdotool")
    native.add_argument("--native-macos-dialogs", action="store_true",
                        help="Use macOS native file dialogs with System Events")
    args = parser.parse_args()
    if args.native_linux_dialogs and (not os.environ.get("DISPLAY") or not shutil.which("xdotool")):
        parser.error("The native dialog test needs X11 and xdotool")
    if args.native_macos_dialogs and platform.system() != "Darwin":
        parser.error("The macOS dialog test needs a macOS graphical session")
    if args.native_macos_dialogs and not all(os.environ.get(key) for key in
                                           ("RUNNER_TEMP", "CW_VSCODE_MACOS_DIALOG_HELPER")):
        parser.error("The macOS dialog test needs the compiled screenshot button helper and a runner temporary directory")
    code = args.code.resolve(strict=True)
    binary = args.binary.resolve(strict=True)
    extension = args.extension.resolve(strict=True)

    with tempfile.TemporaryDirectory(prefix="configwitness-vscode-") as directory:
        temporary = Path(directory)
        workspace = temporary / "configwitness-smoke-workspace"
        shutil.copytree(ROOT / "fixtures" / "workspace", workspace)
        rules = json.loads((workspace / "repair.rules.json").read_bytes())
        ide_rule = rules["rules"][0]
        ide_rule["id"] = "ide-api-port"
        ide_rule["requires"]["right"]["value"]["value"] = "8081"
        (workspace / "ide.rules.json").write_text(json.dumps(rules), encoding="utf-8")
        (temporary / "outside.rules.json").write_text(json.dumps(rules), encoding="utf-8")
        git = ["git", "-C", str(workspace), "-c", "user.name=ConfigWitness fixture",
               "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
               "-c", "core.autocrlf=false", "-c", "core.hooksPath=" + str(temporary / "disabled-hooks")]
        git_env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        subprocess.run([*git, "init", "--quiet", "--template="], env=git_env, check=True)
        sample = workspace / ".env.example"
        original = sample.read_bytes()
        sample.write_bytes(original.replace(b"HOST_PORT=8080", b"HOST_PORT=8081"))
        subprocess.run([*git, "add", "."], env=git_env, check=True)
        subprocess.run([*git, "commit", "--quiet", "-m", "base"], env=git_env, check=True)
        sample.write_bytes(original)
        subprocess.run([*git, "commit", "--quiet", "-am", "head"], env=git_env, check=True)
        messages = ("ConfigWitness save refresh passed.", "ConfigWitness editor commands passed.",
                    "ConfigWitness extension smoke passed.")
        native_dialogs = None
        if args.native_linux_dialogs:
            messages += ("ConfigWitness native Linux file dialogs passed.",)
            native_dialogs = "linux"
        if args.native_macos_dialogs:
            messages += ("ConfigWitness native macOS file dialogs passed.",)
            native_dialogs = "macos"
        launch_editor(code, binary, extension, workspace, temporary, "ide.rules.json", "smoke.js",
                      messages, native_dialogs=native_dialogs)


if __name__ == "__main__":
    main()
