"""Collect a review bundle of notices from verified dependency archives."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import tarfile
import tomllib


ROOT = Path(__file__).resolve().parent.parent
STUDIO_NOTICES = ROOT / "apps/studio/generated/studio.bundle.licenses.md"
MAX_NOTICE_BYTES = 2 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def load_notices(item, cache):
    if (not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", item["name"]) or
            not re.fullmatch(r"[0-9][A-Za-z0-9.+-]*", item["version"])):
        raise ValueError("Invalid registry package identity")
    prefix = f"{item['name']}-{item['version']}"
    checksum = item["registry_archive_sha256"]
    for archive in sorted(cache.glob(f"*/{prefix}.crate")):
        if digest(archive.read_bytes()) != checksum:
            continue
        with tarfile.open(archive, "r:gz") as package:
            for name in item["notice_filenames"]:
                member = package.getmember(f"{prefix}/{name}")
                if not member.isfile() or member.size > MAX_NOTICE_BYTES:
                    raise ValueError(f"Invalid notice in {prefix}")
                yield name, package.extractfile(member).read()
        return
    raise FileNotFoundError(f"Missing checked registry archive for {prefix}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, required=True)
    args = parser.parse_args()
    inventory = json.loads(args.inventory.read_bytes())
    lock = (ROOT / "Cargo.lock").read_bytes()
    lockfile = digest(lock)
    if inventory["lockfile_sha256"] != lockfile:
        parser.error("The notice inventory must match the current Cargo.lock.")
    if inventory["without_declared_license"] or inventory["without_verified_registry_archive"]:
        parser.error("A complete verified dependency inventory is required.")
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry" / "cache"
    locked_checksums = {(package["name"], package["version"], package.get("source")): package.get("checksum")
                        for package in tomllib.loads(lock.decode("utf-8"))["package"]}
    reference = {}
    files = {}
    for item in inventory["dependencies"]:
        source = f"{item['name']}@{item['version']}"
        checksum = locked_checksums.get((item["name"], item["version"], item["source"]))
        if checksum is None or checksum != item["registry_archive_sha256"]:
            raise ValueError(f"The recorded archive differs from the lockfile for {source}")
        details = {"license_expression": item["license_expression"], "archive_sha256": item["registry_archive_sha256"],
                   "notices": {}}
        for name, content in load_notices(item, cache):
            checksum = digest(content)
            files[checksum] = content
            details["notices"][name] = f"rust/{checksum}.txt"
        if not details["notices"]:
            raise ValueError(f"No notice text found for {source}")
        reference[source] = details
    studio = STUDIO_NOTICES.read_bytes()
    target = args.out_dir.resolve()
    target.mkdir()
    (target / "rust").mkdir()
    for checksum, content in files.items():
        (target / "rust" / f"{checksum}.txt").write_bytes(content)
    (target / "studio-bundle-licenses.md").write_bytes(studio)
    report = {"schema_version": "configwitness-dependency-notice-review/1", "cargo_lock_sha256": lockfile,
              "rust_packages": len(reference), "distinct_rust_notice_files": len(files),
              "studio_notice_sha256": digest(studio), "rust": reference}
    (target / "notice-index.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: value for key, value in report.items() if key != "rust"}))


if __name__ == "__main__":
    main()
