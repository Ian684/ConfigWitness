"""Report host capabilities without contacting the network."""
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys


def probe(name, *args):
    executable = shutil.which(name)
    if executable is None and name in {"cargo", "rustc"} and os.name == "nt":
        candidate = Path.home() / ".cargo" / "bin" / f"{name}.exe"
        executable = str(candidate) if candidate.is_file() else None
    if executable is None:
        return {"status": "missing"}
    try:
        result = subprocess.run(
            [executable, *args], capture_output=True, text=True, timeout=10,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        return {"status": type(error).__name__}
    return {
        "status": "available" if result.returncode == 0 else "failed",
        "exit_code": result.returncode,
        "version": result.stdout.strip() if result.returncode == 0 else None,
    }


def main():
    tools = {
        "rustc": probe("rustc", "--version"),
        "cargo": probe("cargo", "--version"),
        "git": probe("git", "--version"),
        "node": probe("node", "--version"),
        "pnpm": probe("pnpm", "--version"),
        "compose": probe("docker", "compose", "version", "--short"),
    }
    packages = {}
    for name in ("pydantic-settings", "pydantic", "python-dotenv", "pytest", "jsonschema"):
        try:
            packages[name] = importlib.metadata.version(name)
        except importlib.metadata.PackageNotFoundError:
            packages[name] = None
    print(json.dumps({
        "platform": platform.platform(), "python": platform.python_version(),
        "tools": tools, "oracle_packages": packages,
    }, indent=2))
    return 0 if all(tools[name]["status"] == "available" for name in ("rustc", "cargo", "git")) else 2


if __name__ == "__main__":
    sys.exit(main())
