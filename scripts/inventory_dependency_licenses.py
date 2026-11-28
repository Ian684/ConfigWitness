"""Inventory declared Rust dependency licenses from the locked native builds."""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import tarfile
import tomllib


ROOT = Path(__file__).resolve().parent.parent
TARGETS = ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin")
LICENSE_PREFIXES = ("LICENSE", "LICENCE", "COPYING", "NOTICE")


def native_dependencies(target):
    data = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", target],
        cwd=ROOT, timeout=45,
    ))
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    pending = list(data["workspace_members"])
    visited = set()
    while pending:
        item = pending.pop()
        if item in visited:
            continue
        visited.add(item)
        pending.extend(edge["pkg"] for edge in nodes[item]["deps"]
                       if any(kind["kind"] in (None, "build") for kind in edge["dep_kinds"]))
    return [entry for entry in data["packages"] if entry["id"] in visited and entry["source"] is not None]


def registry_notices(item, checksums, cache):
    identity = (item["name"], item["version"], item["source"])
    checksum = checksums.get(identity)
    if not checksum:
        return None, []
    package = f"{item['name']}-{item['version']}"
    for archive in sorted(cache.glob(f"*/{package}.crate")):
        if hashlib.sha256(archive.read_bytes()).hexdigest() != checksum:
            continue
        with tarfile.open(archive, "r:gz") as contents:
            notices = sorted(
                path.relative_to(package).as_posix() for member in contents
                if member.isfile()
                and (path := PurePosixPath(member.name)).is_relative_to(package)
                and path.name.upper().startswith(LICENSE_PREFIXES)
            )
        return checksum, notices
    return None, []


def inventory(lockfile):
    entries = tomllib.loads(lockfile.decode("utf-8"))["package"]
    checksums = {(item["name"], item["version"], item.get("source")): item.get("checksum") for item in entries}
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry" / "cache"
    packages = {}
    for target in TARGETS:
        for item in native_dependencies(target):
            if item["id"] not in packages:
                checksum, notices = registry_notices(item, checksums, cache)
                packages[item["id"]] = {
                    "name": item["name"], "version": item["version"], "source": item["source"],
                    "license_expression": item["license"], "declared_license_file": item["license_file"],
                    "registry_archive_sha256": checksum, "notice_filenames": notices, "targets": [],
                }
            packages[item["id"]]["targets"].append(target)
    return sorted(packages.values(), key=lambda item: (item["name"], item["version"], item["source"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    lockfile = (ROOT / "Cargo.lock").read_bytes()
    dependencies = inventory(lockfile)
    missing = [item["name"] for item in dependencies if not (item["license_expression"] or item["declared_license_file"])]
    unverified = [f"{item['name']}@{item['version']}" for item in dependencies if not item["registry_archive_sha256"]]
    receipt = {
        "schema_version": "configwitness-dependency-license-inventory/1",
        "lockfile_sha256": hashlib.sha256(lockfile).hexdigest(),
        "targets": TARGETS,
        "scope": "Cargo normal and build dependency closure from the workspace roots",
        "dependencies": dependencies,
        "without_declared_license": missing,
        "without_verified_registry_archive": unverified,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"packages": len(dependencies), "without_declared_license": missing,
                      "without_verified_registry_archive": unverified}))
    return int(bool(missing or unverified))


if __name__ == "__main__":
    raise SystemExit(main())
