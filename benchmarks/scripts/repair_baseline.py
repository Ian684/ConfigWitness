"""E06 compare a first-literal edit with a verified patch using pinned Compose."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

from compose_holdout import ROOT, reference


PIN = "2.40.3+ds1-0ubuntu1~24.04.1"
TARGET = "repair-target"
PROTECTED = "protected-value"
SCENARIO = "repair-oracle"
CASES = (
    ("cache-protection", {"CACHE_ENABLED": "0", "FALLBACK_ENABLED": "0"},
     [("FALLBACK_ENABLED", ["1"]), ("CACHE_ENABLED", ["1"])], "verified", [True, False]),
    ("unhelpful-port", {"PORT": "8080", "WORKER_PORT": "7777"},
     [("PORT", ["8081", "9080"])], "verified", [False, True]),
    ("no-safe-cache-edit", {"CACHE_ENABLED": "0", "FALLBACK_ENABLED": "0"},
     [("FALLBACK_ENABLED", ["1"])], "no_safe_candidate", [True, False]),
)


def sample_bytes(values):
    return "".join(f"{name}={value}\n" for name, value in values.items()).encode("ascii")


def equals(name, value):
    return {"op": "compare", "operation": "equal",
            "left": {"kind": "key", "key": {"scope": "service", "owner": "api", "name": name}},
            "right": {"kind": "literal", "value": {"type": "string", "value": value}}}


def observe(distro, folder, values, cache_case):
    result = reference(distro, folder, ["-p", "cw-repair-oracle", "config", "--format", "json"], values)
    if result.returncode:
        return {"exit_code": result.returncode, "target_satisfied": None, "protected_satisfied": None}
    observed = json.loads(result.stdout)["services"]["api"]["environment"]
    if cache_case:
        target = observed["CACHE_ENABLED"] == "1" or observed["FALLBACK_ENABLED"] == "1"
        protected = observed["FALLBACK_ENABLED"] == "0"
    else:
        target = observed["PORT"] == "9080"
        protected = observed["WORKER_PORT"] == "7777"
    return {"exit_code": 0, "observed": observed, "target_satisfied": target, "protected_satisfied": protected}


def outcomes(row):
    return [row["target_satisfied"], row["protected_satisfied"]]


def evaluate(case, binary, distro, folder):
    name, initial, candidates, expected_status, expected_naive = case
    cache_case = "CACHE_ENABLED" in initial
    target = {"op": "or", "terms": [equals("CACHE_ENABLED", "1"), equals("FALLBACK_ENABLED", "1")]}
    protected = equals("FALLBACK_ENABLED", "0")
    if not cache_case:
        target = equals("PORT", "9080")
        protected = equals("WORKER_PORT", "7777")

    def write(name, data):
        (folder / name).write_text(json.dumps(data), encoding="ascii")

    write("compose.json", {"services": {"api": {"image": "fixture:synthetic", "environment": {
        setting: "${" + setting + "}" for setting in initial
    }}}})
    write("scenario.json", {
        "schema_version": "configwitness-scenario/1", "id": SCENARIO, "platform": "linux",
        "compose_files": ["compose.json"], "env_files": [], "profiles": [], "versions": {"compose": "2.40.3"},
        "assumptions": [], "limits": {"files": 20, "bytes_per_file": 131072, "depth": 4},
        "secret_policy": "symbolic",
    })
    write("rules.json", {"schema_version": "configwitness-rules/1", "rules": [
        {"id": TARGET, "code": "CW006", "severity": "error", "requires": target},
        {"id": PROTECTED, "code": "CW007", "severity": "error", "requires": protected},
    ]})
    write("domain.json", {"schema_version": "configwitness-domain/1", "variables": [
        {"key": {"scope": "host_interpolation", "owner": SCENARIO, "name": key}, "weight": 1,
         "values": [{"state": "known", "value": {"type": "string", "value": value}} for value in values]}
        for key, values in candidates
    ]})
    sample = folder / ".env.example"
    sample.write_bytes(sample_bytes(initial))
    original = observe(distro, folder, initial, cache_case)
    key, values = candidates[0]
    naive = observe(distro, folder, {**initial, key: values[0]}, cache_case)
    command = [binary, "repair", "--scenario", "scenario.json", "--rules", "rules.json", "--domain", "domain.json",
               "--finding", TARGET, "--allow", ".env.example"]
    preview = subprocess.run(command, cwd=folder, capture_output=True, timeout=30)
    preserved = sample.read_bytes() == sample_bytes(initial)
    report = json.loads(preview.stdout) if preview.returncode == 0 else {}
    proposals = report.get("candidates", [])
    guided = None
    patch = proposals[0]["patch"] if proposals else None
    patch_exit = None
    if patch and preserved:
        applied = subprocess.run(["git", "apply", "--unidiff-zero", "-"], cwd=folder,
                                 input=patch.encode("ascii"), capture_output=True, timeout=10)
        patch_exit = applied.returncode
        if patch_exit == 0:
            patched = dict(line.split("=", 1) for line in sample.read_text(encoding="ascii").splitlines())
            guided = observe(distro, folder, patched, cache_case)

    passed = (outcomes(original) == [False, True] and outcomes(naive) == expected_naive
              and report.get("status") == expected_status and not report.get("incomplete") and preserved)
    if expected_status == "verified":
        passed = passed and guided is not None and outcomes(guided) == [True, True]
    else:
        passed = passed and not proposals and report.get("rejected_protected", 0) > 0
    return {"case": name, "expected_guided_status": expected_status, "expected_naive_outcomes": expected_naive,
            "original": original, "naive_edit": {key: values[0]}, "naive": naive, "guided": guided,
            "preview_exit": preview.returncode, "preview_status": report.get("status"),
            "preview_error": preview.stderr.decode("utf-8", errors="replace").strip() if preview.returncode else None,
            "preview_preserved_bytes": preserved, "considered": report.get("considered"),
            "rejected_protected": report.get("rejected_protected"),
            "patch_exit": patch_exit, "patch": patch, "cost": proposals[0]["cost"] if proposals else None,
            "passed": passed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--wsl-distro", default=os.environ.get("CW_COMPOSE_WSL_DISTRO"))
    args = parser.parse_args()
    if not args.wsl_distro:
        parser.error("--wsl-distro or CW_COMPOSE_WSL_DISTRO is required")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="cw-repair-baseline-") as directory:
        root = Path(directory)
        version = reference(args.wsl_distro, root, ["version", "--short"], {})
        build = version.stdout.decode("utf-8").strip().removeprefix("v")
        rows = []
        if version.returncode == 0 and build == PIN:
            for case in CASES:
                folder = root / case[0]
                folder.mkdir()
                rows.append(evaluate(case, binary, args.wsl_distro, folder))
    passed = len(rows) == len(CASES) and all(row["passed"] for row in rows)
    receipt = {
        "schema_version": "configwitness-repair-baseline/1", "compose_version": build,
        "compose_version_exit": version.returncode, "platform": platform.platform(), "passed": passed,
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "reference_command": "docker compose config --format json", "runtime_replay": "not_run",
        "baseline": "Apply the first declared replacement literal. The comparison does not search for a second edit.",
        "cases": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"oracle": build, "passed": passed,
                      "cases": {row["case"]: row["passed"] for row in rows}}))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
