
"""Package a locally tested development binary and the matching documentation."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
QUICKSTART_FIXTURE = tuple(f"fixtures/workspace/{name}" for name in (
    ".env.example", "app.py", "compose.yaml", "settings example.py",
    "repair.rules.json", "repair.domain.json", "declared.env", "drift-policy.json",
    "scenario-environment.json", "scenario-image.json", "scenario-testing.json", "with-declared-env.yaml",
))
DEVELOPER_ASSETS = (
    "sdk/python/confsequence.py", "sdk/python/example.py", "docs/api/openapi.json",
    *(f"schemas/{name}/v1.json" for name in (
        "cir", "coverage-evidence", "domain", "drift-policy", "environment", "findings",
        "rules", "scenario", "scenario-draft", "witness",
    )),
)
QUICKSTART_DOCS = (
    "README.md", "docs/quickstart-zh-TW.md", "docs/semantics/SUPPORT.md",
)
STUDIO_NOTICES = "apps/studio/generated/studio.bundle.licenses.md"
QUICKSTART_REFERENCES = (
    ".github/workflows/sarif-example.yml",
    "docs/DESIGN.md", "docs/EVIDENCE.md", "docs/USAGE.md", "docs/REAL_PROJECTS.md",
    "benchmarks/raw/compose-native-macos-20261128.json",
    "benchmarks/raw/compose-native-windows-20261128.json",
    "benchmarks/raw/repair-demo-recording-confsequence-windows-wsl-20261130.json",
    "benchmarks/raw/semantic-diff-linux-20261128.json",
)


def third_party_files(directory: Path):
    index = directory / "notice-index.json"
    report = json.loads(index.read_bytes())
    if report["cargo_lock_sha256"] != hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest():
        raise ValueError("Third-party notices do not match Cargo.lock")
    if report["studio_notice_sha256"] != hashlib.sha256((ROOT / STUDIO_NOTICES).read_bytes()).hexdigest():
        raise ValueError("Third-party notices do not match the Studio bundle")
    expected = {path for package in report["rust"].values() for path in package["notices"].values()}
    notices = {f"rust/{path.name}": path for path in (directory / "rust").glob("*.txt")}
    if not expected or expected != notices.keys() or any(
        hashlib.sha256(path.read_bytes()).hexdigest() != path.stem for path in notices.values()
    ):
        raise ValueError("Third-party notice files are incomplete or differ from the index")
    return [("third-party-notices/notice-index.json", index),
            *((f"third-party-notices/{name}", path) for name, path in sorted(notices.items()))]


def make_archive(binary: Path, destination: Path, platform: str, notices: Path):
    names = (*QUICKSTART_DOCS, *QUICKSTART_REFERENCES, STUDIO_NOTICES, "docs/demo.gif",
             "docs/demo.cast", "STATUS.md", "SECURITY.md", "CHANGELOG.md", "LICENSE")
    filenames = [(name, ROOT / name) for name in (*names, *QUICKSTART_FIXTURE, *DEVELOPER_ASSETS)]
    files = [
        ("confsequence.exe" if platform == "windows-x64" else "confsequence", binary),
        *filenames,
        *third_party_files(notices),
    ]
    if platform == "windows-x64":
        with zipfile.ZipFile(destination, "x", zipfile.ZIP_DEFLATED, compresslevel=9) as package:
            for name, source in files:
                info = zipfile.ZipInfo(name, date_time=(2026, 11, 28, 0, 0, 0))
                package.writestr(info, source.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    else:
        with tarfile.open(destination, "x:gz", format=tarfile.PAX_FORMAT) as package:
            for name, source in files:
                content = source.read_bytes()
                info = tarfile.TarInfo(name)
                info.mode = 0o755 if name == "confsequence" else 0o644
                info.size = len(content)
                package.addfile(info, io.BytesIO(content))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--platform", required=True, choices=["windows-x64", "linux-x64", "macos-x64", "macos-arm64"])
    parser.add_argument("--third-party-notices", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--version", default="0.1.0-dev",
                        help="Archive version; a release version must match the executable's reported version")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    version = subprocess.check_output([binary, "doctor"], text=True).strip()
    operating_system, architecture = args.platform.split("-")
    expected_arch = {"x64":"x86_64","arm64":"aarch64"}[architecture]
    if not version.endswith(f"({expected_arch}-{operating_system})"):
        parser.error("The executable did not report the requested platform.")
    if not args.version.endswith("-dev") and not version.startswith(f"Confsequence {args.version} "):
        parser.error("The executable reports a different version than the requested release.")
    args.out.mkdir(parents=True, exist_ok=True)
    extension = "zip" if args.platform == "windows-x64" else "tar.gz"
    destination = args.out / f"confsequence-{args.version}-{args.platform}.{extension}"
    make_archive(binary, destination, args.platform, args.third_party_notices)
    digest = hashlib.sha256(destination.read_bytes()).hexdigest()
    print(f"{digest}  {destination.name}")


if __name__ == "__main__":
    main()
