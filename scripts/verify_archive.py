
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

from package_dev import QUICKSTART_FIXTURE


def read_members(archive, executable, bundled_fixture):
    fixture_names = QUICKSTART_FIXTURE if bundled_fixture else ()
    if os.name == "nt":
        with zipfile.ZipFile(archive) as package:
            assert package.testzip() is None
            content = package.read(executable)
            assert all(package.getinfo(name).file_size <= 65536 for name in fixture_names)
            fixture_files = {name: package.read(name) for name in fixture_names}
    else:
        with tarfile.open(archive, "r:gz") as package:
            member = package.getmember(executable)
            assert member.isfile() and member.mode == 0o755
            content = package.extractfile(member).read()
            fixture_files = {}
            for name in fixture_names:
                member = package.getmember(name)
                assert member.isfile() and member.size <= 65536
                fixture_files[name] = package.extractfile(member).read()
    return content, fixture_files


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--verify-bundled-fixture", action="store_true")
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    windows = os.name == "nt"
    executable = "configwitness.exe" if windows else "configwitness"
    started = time.perf_counter()
    content, fixture_files = read_members(archive, executable, args.verify_bundled_fixture)
    with tempfile.TemporaryDirectory(prefix="configwitness-archive-smoke-") as directory:
        binary = Path(directory) / executable
        binary.write_bytes(content)
        if not windows:
            binary.chmod(0o700)
        for name, data in fixture_files.items():
            target = Path(directory) / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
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

        fixture = Path(directory) / ("fixtures/workspace" if fixture_files else "sample")
        expected_source = "settings example.py" if fixture_files else "settings.py"
        if not fixture_files:
            fixture.mkdir()
            (fixture / expected_source).write_text(
                "from pydantic import Field\n"
                "from pydantic_settings import BaseSettings\n"
                "class Settings(BaseSettings):\n"
                "    port: int = Field(0, ge=1)\n",
                encoding="utf-8",
            )
        scan = json.loads(command("scan", "scan", fixture, "--format", "json", "--fail-on", "never"))
        assert any(finding["rule"] == "CW002" and finding["status"] == "proven_in_model"
                   and finding["sources"][0]["path"] == expected_source for finding in scan["findings"])
        first_diagnostic_seconds = time.perf_counter() - started
        if fixture_files:
            explained = json.loads(command(
                "explain", "explain", "PORT", "--root", fixture, "--scope", "service:api", "--format", "json",
            ))
            assert any(entry["key"]["name"] == "PORT" and entry["key"]["owner"] == "api"
                       and entry["value"]["state"] == "known" for entry in explained["matches"])
        witness = command("witness", "counterexamples")
        assert json.loads(witness)["queries"][0]["status"]=="sat"
    print(json.dumps({"archive":archive.name,"sha256":hashlib.sha256(archive.read_bytes()).hexdigest(),
                      "binary_sha256":hashlib.sha256(content).hexdigest(),"doctor":doctor,"status":"verified",
                      "steps_seconds":steps, "first_diagnostic_seconds":first_diagnostic_seconds,
                      "fixture": "bundled" if fixture_files else "generated"}))


if __name__=="__main__":
    main()
