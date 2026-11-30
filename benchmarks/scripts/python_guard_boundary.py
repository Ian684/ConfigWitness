"""Check that unsupported guarded Python reads stay Unknown instead of clear."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

from holdout import ROOT
from run import memory_total


FIXTURE = "benchmarks/fixtures/python-guard-boundary-1.json"
PROTOCOL = "benchmarks/fixtures/PYTHON_GUARD_BOUNDARY_1.md"
SCRIPT = "benchmarks/scripts/python_guard_boundary.py"
SCAN = ["scan", ".", "--scenario", "scenario.json", "--format", "json", "--fail-on", "never"]


def observe(binary, source, case, directory):
    source_path = directory / "app.py"
    source_path.write_bytes(source)
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR") if key in os.environ}
    bindings = []
    for name in case["declare"]:
        value = {"state": "missing"}
        if name in case["env"]:
            value = {"state": "known", "value": {"type": "string", "value": case["env"][name]}}
        bindings.append({"key": {"name": name, "owner": "app.py", "scope": "process"}, "value": value})
    metadata = {"schema_version": "configwitness-environment/1", "bindings": bindings}
    scenario = {"schema_version": "configwitness-scenario/1", "id": "python-guard-boundary", "platform": "windows",
                "compose_files": [], "env_files": [], "profiles": [], "environment_ref": "metadata.json",
                "versions": {"python": "3.12.10"}, "assumptions": [], "secret_policy": "symbolic",
                "limits": {"files": 20, "bytes_per_file": 65536, "depth": 4}}
    (directory / "metadata.json").write_text(json.dumps(metadata), encoding="ascii")
    (directory / "scenario.json").write_text(json.dumps(scenario), encoding="ascii")
    runtime = subprocess.run([sys.executable, "-I", "-S", source_path], cwd=directory,
                             env={**env, **case["env"]}, capture_output=True, timeout=10)
    last_line = runtime.stderr.decode("utf-8", errors="replace").strip().splitlines()[-1:]
    error = case["required"]
    oracle_ok = (runtime.returncode == 0 and not last_line) if error is None else (
        runtime.returncode != 0 and last_line == [f"KeyError: {error!r}"])
    scanner_env = {**env, "PATH": os.environ["PATH"]} if "PATH" in os.environ else env
    scan = subprocess.run([binary, *SCAN], cwd=directory, env=scanner_env, capture_output=True, timeout=20)
    report = json.loads(scan.stdout) if scan.returncode == 0 else {}
    findings = [item for item in report.get("findings", []) if item["rule"] == "CW001"]
    proven = [item for item in findings if item["status"] == "proven_in_model"]
    unsupported = any(issue.get("kind") == "unsupported_source" and issue.get("path") == "app.py"
                      for issue in report.get("issues", []))
    exact = error is not None and len(proven) == 1 and any(
        span["path"] == "app.py" and span["line"] == case["line"]
        and 0 <= span["start_byte"] < span["end_byte"] <= len(source)
        and error.encode("ascii") in source[span["start_byte"]:span["end_byte"]]
        for span in proven[0]["sources"])
    if proven:
        outcome = "defect" if exact else "false_proven"
    elif unsupported or any(item["status"] == "inconclusive" for item in findings):
        outcome = "unknown"
    else:
        outcome = "clear"
    accepted = {"defect", "unknown"} if error is not None else {"unknown"}
    return {"case": case["id"], "family": case["family"], "oracle_defect": error is not None,
            "reference_matches_frozen_label": oracle_ok, "reference_exit": runtime.returncode,
            "reference_last_line": last_line, "scanner_exit": scan.returncode, "outcome": outcome,
            "unsupported_source": unsupported, "findings": findings,
            "passed": oracle_ok and scan.returncode == 0 and outcome in accepted}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    freeze = subprocess.check_output(["git", "log", "--diff-filter=A", "--format=%H", "--", FIXTURE],
                                     cwd=ROOT, text=True, timeout=15).strip()
    if not freeze or subprocess.run(["git", "diff", "--quiet", freeze, "--", FIXTURE, PROTOCOL, SCRIPT],
                                    cwd=ROOT, timeout=15).returncode:
        parser.error("Use the frozen protocol, case manifest and evaluator.")
    data = (ROOT / FIXTURE).read_bytes()
    fixture = json.loads(data)
    if platform.system() != "Windows" or platform.python_version() != fixture["python"]:
        parser.error("Use the frozen Windows CPython build.")
    rows = []
    with tempfile.TemporaryDirectory(prefix="cw-python-boundary-") as scratch:
        for case in fixture["cases"]:
            directory = Path(scratch) / case["id"]
            directory.mkdir()
            rows.append(observe(binary, fixture["programs"][case["family"]].encode("ascii"), case, directory))
    outcomes = ("defect", "unknown", "clear", "false_proven")
    summary = {"cases": len(rows), "passed": sum(row["passed"] for row in rows),
               "reference_agreed": sum(row["reference_matches_frozen_label"] for row in rows),
               "silently_cleared_defects": sum(row["oracle_defect"] and row["outcome"] == "clear" for row in rows),
               "outcomes": {name: sum(row["outcome"] == name for row in rows) for name in outcomes},
               "by_family": {family: sum(row["passed"] for row in rows if row["family"] == family)
                             for family in fixture["programs"]}}
    result = {"schema_version": "configwitness-python-guard-boundary/1", "fixture_commit": freeze,
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "fixture_sha256": hashlib.sha256(data).hexdigest(), "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "python": platform.python_version(), "scanner_command": SCAN,
              "host": {"os": platform.platform(), "processor": platform.processor(), "memory_bytes": memory_total()},
              "summary": summary, "cases": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary))
    return int(summary["cases"] != summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
