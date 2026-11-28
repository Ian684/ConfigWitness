
"""ConfigWitness v1 schema client using an explicitly selected local executable."""
import json
import os
from pathlib import Path
import subprocess


class Client:
    def __init__(self, executable: Path):
        if not executable.is_absolute():
            raise ValueError("An absolute ConfigWitness executable path is required")
        self.executable = executable.resolve(strict=True)

    def scan(self, workspace: Path) -> dict:
        return self._command(
            "configwitness-scan/1", "scan", str(workspace.resolve(strict=True)),
            "--format", "json", "--fail-on", "never",
        )

    def explain(self, workspace: Path, key: str, *, scope: str | None = None) -> dict:
        if not key or key.startswith("-"):
            raise ValueError("A valid setting key is required")
        args = ["explain", key, "--root", str(workspace.resolve(strict=True)), "--format", "json"]
        if scope:
            args.extend(["--scope", scope])
        return self._command("configwitness-explain/1", *args)

    def _command(self, schema: str, *arguments: str) -> dict:
        env = {name: os.environ[name] for name in ("PATH", "SystemRoot", "WINDIR") if name in os.environ}
        result = subprocess.run(
            [self.executable, *arguments], cwd=self.executable.parent, env=env,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30, check=False,
        )
        if result.returncode != 0 or len(result.stdout) > 8 * 1024 * 1024:
            raise RuntimeError("ConfigWitness could not produce a bounded report")
        document = json.loads(result.stdout)
        if document.get("schema_version") != schema:
            raise ValueError("Unsupported ConfigWitness response schema")
        return document
