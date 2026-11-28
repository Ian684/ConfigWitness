
"""Verify an extracted development binary without installing packages."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tarfile
import tempfile
import time
import zipfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--archive", required=True, type=Path)
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    windows = os.name == "nt"
    executable = "configwitness.exe" if windows else "configwitness"
    started = time.perf_counter()
    if windows:
        with zipfile.ZipFile(archive) as package:
            assert package.testzip() is None
            content = package.read(executable)
    else:
        with tarfile.open(archive, "r:gz") as package:
            member = package.getmember(executable)
            assert member.isfile() and member.mode == 0o755
            content = package.extractfile(member).read()
    with tempfile.TemporaryDirectory(prefix="configwitness-archive-smoke-") as directory:
        binary = Path(directory) / executable
        binary.write_bytes(content)
        if not windows:
            binary.chmod(0o700)
        steps = {"extract": time.perf_counter() - started}
        env = {name: os.environ[name] for name in ("SystemRoot", "WINDIR") if name in os.environ}

        def command(name, *arguments):
            step_started = time.perf_counter()
            output = subprocess.check_output(
                [binary, *arguments], cwd=directory, env=env, timeout=10,
            )
            steps[name] = time.perf_counter() - step_started
            return output

        doctor = command("doctor", "doctor").decode("utf-8").strip()
        demo = command("demo", "demo", "--format", "json")
        architecture = {"amd64":"x86_64","arm64":"aarch64"}.get(platform.machine().lower(),platform.machine().lower())
        operating_system = {"darwin":"macos"}.get(platform.system().lower(),platform.system().lower())
        assert doctor.endswith(f"({architecture}-{operating_system})")
        assert json.loads(demo)["schema_version"]=="configwitness-cir/1"

        fixture = Path(directory) / "sample"
        fixture.mkdir()
        (fixture / "settings.py").write_text(
            "from pydantic import Field\n"
            "from pydantic_settings import BaseSettings\n"
            "class Settings(BaseSettings):\n"
            "    port: int = Field(0, ge=1)\n",
            encoding="utf-8",
        )
        scan = json.loads(command("scan", "scan", fixture, "--format", "json", "--fail-on", "never"))
        assert any(finding["rule"] == "CW002" and finding["status"] == "proven_in_model"
                   and finding["sources"][0]["path"] == "settings.py" for finding in scan["findings"])
        first_diagnostic_seconds = time.perf_counter() - started
        witness = command("witness", "counterexamples")
        assert json.loads(witness)["queries"][0]["status"]=="sat"
    print(json.dumps({"archive":archive.name,"sha256":hashlib.sha256(archive.read_bytes()).hexdigest(),
                      "binary_sha256":hashlib.sha256(content).hexdigest(),"doctor":doctor,"status":"verified",
                      "steps_seconds":steps, "first_diagnostic_seconds":first_diagnostic_seconds}))


if __name__=="__main__":
    main()
