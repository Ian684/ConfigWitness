
"""Verify an extracted development binary without installing packages."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import posixpath
import re
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
from urllib.parse import unquote, urlsplit

from package_dev import DEVELOPER_ASSETS, QUICKSTART_DOCS, QUICKSTART_FIXTURE, STUDIO_NOTICES


def read_members(archive, executable, asset_names):
    if os.name == "nt":
        with zipfile.ZipFile(archive) as package:
            assert package.testzip() is None
            content = package.read(executable)
            assert all(package.getinfo(name).file_size <= 65536 for name in asset_names)
            assets = {name: package.read(name) for name in asset_names}
    else:
        with tarfile.open(archive, "r:gz") as package:
            member = package.getmember(executable)
            assert member.isfile() and member.mode == 0o755
            content = package.extractfile(member).read()
            assets = {}
            for name in asset_names:
                member = package.getmember(name)
                assert member.isfile() and member.size <= 65536
                assets[name] = package.extractfile(member).read()
    return content, assets


def verify_doc_links(archive, docs):
    if os.name == "nt":
        with zipfile.ZipFile(archive) as package:
            files = {item.filename for item in package.infolist() if not item.is_dir()}
    else:
        with tarfile.open(archive, "r:gz") as package:
            files = {item.name for item in package if item.isfile()}
    checked = 0
    for name, source in docs.items():
        for link in re.findall(r"\]\(([^\s)]+)\)", source.decode("utf-8")):
            parsed = urlsplit(link)
            if parsed.scheme or parsed.netloc or not parsed.path:
                continue
            destination = posixpath.normpath(posixpath.join(posixpath.dirname(name), unquote(parsed.path)))
            if destination not in files:
                raise ValueError(f"Archive link {name} -> {destination} is unavailable")
            checked += 1
    return checked


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--verify-bundled-fixture", action="store_true")
    parser.add_argument("--verify-sdk", action="store_true", help="Run the trusted archive's bundled SDK example")
    parser.add_argument("--verify-docs", action="store_true", help="Check that local quickstart links resolve inside the archive")
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    windows = os.name == "nt"
    executable = "configwitness.exe" if windows else "configwitness"
    started = time.perf_counter()
    bundled_fixture = args.verify_bundled_fixture or args.verify_sdk
    asset_names = QUICKSTART_FIXTURE if bundled_fixture else ()
    if args.verify_sdk:
        asset_names += DEVELOPER_ASSETS
    if args.verify_docs:
        asset_names += (*QUICKSTART_DOCS, STUDIO_NOTICES)
    content, assets = read_members(archive, executable, asset_names)
    links = verify_doc_links(archive, {name: assets[name] for name in QUICKSTART_DOCS}) if args.verify_docs else None
    if args.verify_docs:
        assert b"## react-dom" in assets[STUDIO_NOTICES] and b"MIT License" in assets[STUDIO_NOTICES]
    with tempfile.TemporaryDirectory(prefix="configwitness-archive-smoke-") as directory:
        binary = Path(directory) / executable
        binary.write_bytes(content)
        if not windows:
            binary.chmod(0o700)
        for name, data in assets.items():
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

        fixture = Path(directory) / ("fixtures/workspace" if bundled_fixture else "sample")
        expected_source = "settings example.py" if bundled_fixture else "settings.py"
        if not bundled_fixture:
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
        if bundled_fixture:
            explained = json.loads(command(
                "explain", "explain", "PORT", "--root", fixture, "--scope", "service:api", "--format", "json",
            ))
            assert any(entry["key"]["name"] == "PORT" and entry["key"]["owner"] == "api"
                       and entry["value"]["state"] == "known" for entry in explained["matches"])
        if args.verify_sdk:
            sdk_started = time.perf_counter()
            sdk = subprocess.check_output(
                [sys.executable, "-E", "-s", Path(directory) / "sdk/python/example.py", binary, fixture],
                cwd=directory, env=env, timeout=12, text=True,
            )
            assert sdk.strip() == "api known"
            assert json.loads(assets["docs/api/openapi.json"])["openapi"] == "3.1.0"
            for name, data in assets.items():
                if name.startswith("schemas/"):
                    assert json.loads(data)["$schema"] == "https://json-schema.org/draft/2020-12/schema"
            steps["sdk"] = time.perf_counter() - sdk_started
        witness = command("witness", "counterexamples")
        assert json.loads(witness)["queries"][0]["status"]=="sat"
    print(json.dumps({"archive":archive.name,"sha256":hashlib.sha256(archive.read_bytes()).hexdigest(),
                      "binary_sha256":hashlib.sha256(content).hexdigest(),"doctor":doctor,"status":"verified",
                      "steps_seconds":steps, "first_diagnostic_seconds":first_diagnostic_seconds,
                      "fixture": "bundled" if bundled_fixture else "generated", "quickstart_links": links}))


if __name__=="__main__":
    main()
