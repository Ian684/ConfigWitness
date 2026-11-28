#!/usr/bin/env python3
"""Exercise the ConfigWitness extension and a native CLI in VS Code."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--code", type=Path, required=True, help="VS Code executable")
    parser.add_argument("--binary", type=Path, required=True, help="Native ConfigWitness CLI")
    args = parser.parse_args()
    code = args.code.resolve(strict=True)
    binary = args.binary.resolve(strict=True)
    extension = ROOT / "extensions" / "vscode"

    with tempfile.TemporaryDirectory(prefix="configwitness-vscode-") as directory:
        temporary = Path(directory)
        workspace = temporary / "configwitness-smoke-workspace"
        shutil.copytree(ROOT / "fixtures" / "workspace", workspace)
        profile = temporary / "profile"
        settings = profile / "User" / "settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text(json.dumps({
            "configwitness.binaryPath": str(binary),
            "chat.disableAIFeatures": True,
            "chat.agentHost.enabled": False,
            "update.mode": "none",
        }), encoding="utf-8")
        env = dict(os.environ, CW_VSCODE_SMOKE_WORKSPACE=str(workspace))
        # A terminal already running inside VS Code can otherwise forward to its own server.
        env.pop("VSCODE_IPC_HOOK_CLI", None)
        result = subprocess.run([
            str(code), "--verbose", "--disable-extensions", "--disable-workspace-trust",
            "--skip-welcome", "--disable-telemetry", f"--user-data-dir={profile}",
            f"--extensions-dir={temporary / 'extensions'}", f"--extensionDevelopmentPath={extension}",
            f"--extensionTestsPath={extension / 'test' / 'smoke.js'}", str(workspace),
        ], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=90,
            encoding="utf-8", errors="replace", check=False)
        messages = ("ConfigWitness save refresh passed.", "ConfigWitness extension smoke passed.")
        if result.returncode or any(message not in result.stdout for message in messages):
            lines = result.stdout.splitlines()
            error = next((index for index, line in enumerate(lines) if "AssertionError" in line), None)
            context = lines[error:error + 12] if error is not None else lines[-40:]
            raise SystemExit(f"VS Code extension host exited {result.returncode}\n" + "\n".join(context))
        print("\n".join(messages))


if __name__ == "__main__":
    main()
