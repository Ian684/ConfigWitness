"""Run the current Rust and schema phase gates on Windows, macOS or Linux."""
from pathlib import Path
import shutil
import subprocess
import sys


def main():
    root = Path(__file__).resolve().parent.parent
    cargo = shutil.which("cargo")
    if not cargo:
        sys.exit("cargo is required on PATH")
    steps = [
        [sys.executable, "scripts/sync-crate-assets.py", "--check"],
        [cargo, "fmt", "--all", "--", "--check"],
        [cargo, "check", "--workspace", "--locked"],
        [cargo, "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
        [cargo, "test", "--workspace", "--locked", "--offline"],
        [sys.executable, "scripts/check_schemas.py", "--cli"],
    ]
    for command in steps:
        print("+", *command, flush=True)
        result = subprocess.run(command, cwd=root, check=False)
        if result.returncode:
            return result.returncode
    return 0


if __name__ == "__main__":
    sys.exit(main())
