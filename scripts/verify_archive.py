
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
import zipfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--archive", required=True, type=Path)
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    windows = os.name == "nt"
    executable = "configwitness.exe" if windows else "configwitness"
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
        doctor = subprocess.check_output([binary,"doctor"],text=True,timeout=10).strip()
        demo = subprocess.check_output([binary,"demo","--format","json"],timeout=10)
        witness = subprocess.check_output([binary,"counterexamples"],timeout=10)
        architecture = {"amd64":"x86_64","arm64":"aarch64"}.get(platform.machine().lower(),platform.machine().lower())
        operating_system = {"darwin":"macos"}.get(platform.system().lower(),platform.system().lower())
        assert doctor.endswith(f"({architecture}-{operating_system})")
        assert json.loads(demo)["schema_version"]=="configwitness-cir/1"
        assert json.loads(witness)["queries"][0]["status"]=="sat"
    print(json.dumps({"archive":archive.name,"sha256":hashlib.sha256(archive.read_bytes()).hexdigest(),
                      "binary_sha256":hashlib.sha256(content).hexdigest(),"doctor":doctor,"status":"verified"}))


if __name__=="__main__":
    main()
