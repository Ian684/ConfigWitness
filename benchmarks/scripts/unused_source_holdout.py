"""Compare CW009 candidates with independently observed Compose input sensitivity."""

import argparse
from datetime import datetime, timezone
from functools import partial
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import tempfile

from compose_holdout import native_reference, reference
from run import ROOT


FIXTURE = "benchmarks/fixtures/unused-source-holdout.json"
PROTOCOL = "benchmarks/fixtures/UNUSED_SOURCE_HOLDOUT.md"
SAMPLE = b"CW_PROBE=8181\n"
SCENARIO = "unused-source-holdout"
COMMAND = ["scan", ".", "--scenario", "scenario.json", "--format", "json", "--fail-on", "never"]


def run_case(binary, oracle, case, folder):
    folder.mkdir()
    service = {"image": "synthetic:test", **case["service"]}
    compose = json.dumps({"services": {"api": service}}, indent=2)
    (folder / "compose.json").write_text(compose, encoding="ascii")
    (folder / ".env.example").write_bytes(SAMPLE)
    allowed = []
    if "service_env" in case:
        (folder / "service.env").write_bytes(case["service_env"].encode("ascii"))
        allowed.append("service.env")
    profiles = case.get("profiles", [])
    (folder / "scenario.json").write_text(json.dumps({
        "schema_version": "configwitness-scenario/1", "id": SCENARIO, "platform": "linux",
        "compose_files": ["compose.json"], "env_files": allowed, "profiles": profiles, "assumptions": [],
        "versions": {"compose": "2.40.3"}, "secret_policy": "symbolic",
        "limits": {"files": 20, "bytes_per_file": 65536, "depth": 4},
    }), encoding="ascii")

    text = compose + case.get("service_env", "")
    row = {
        "case": case["id"], "family": case["family"], "expected": case["expected"],
        "oracle_expected_uses_value": case["oracle_uses_value"], "oracle_uses_value": None,
        "name_only": "clear" if "CW_PROBE" in text else "candidate",
        "interpolation_text": "clear" if ("$" + "{CW_PROBE}") in text else "candidate",
        "scanner": "unknown", "errors": [],
    }
    try:
        resolved = []
        arguments = ["-p", "cw-unused-source"]
        for profile in profiles:
            arguments.extend(["--profile", profile])
        arguments.extend(["config", "--format", "json"])
        for value in case.get("probe_values", ["8181", "8283"]):
            environment = {} if value is None else {"CW_PROBE": value}
            output = oracle(folder, arguments, environment)
            if output.returncode:
                row["errors"].append(f"compose_exit_{output.returncode}")
                return row
            resolved.append(json.loads(output.stdout)["services"]["api"])
        row["oracle_uses_value"] = resolved[0] != resolved[1]
        row["oracle_service_digests"] = [hashlib.sha256(json.dumps(item, sort_keys=True).encode()).hexdigest()
                                         for item in resolved]
        if row["oracle_uses_value"] != case["oracle_uses_value"]:
            row["errors"].append("reference_disagrees_with_frozen_label")
        report = json.loads(subprocess.check_output([binary, *COMMAND], cwd=folder, timeout=15))
        findings = [finding for finding in report["findings"] if finding["rule"] == "CW009"]
        row["findings"] = findings
        row["coverage_issues"] = report["issues"]
        if findings:
            matching = [finding for finding in findings if finding["keys"] == [
                {"scope": "host_interpolation", "owner": SCENARIO, "name": "CW_PROBE"},
            ]]
            row["scanner"] = "candidate" if len(findings) == len(matching) == 1 and valid_candidate(matching[0]) else "invalid"
        else:
            row["scanner"] = "clear"
        if case["expected"] != "unqualified" and row["scanner"] != case["expected"]:
            row["errors"].append("scanner_disagrees_with_frozen_candidate_label")
        if row["scanner"] == "invalid":
            row["errors"].append("invalid_candidate_evidence_or_status")
    except (OSError, subprocess.SubprocessError, KeyError, ValueError) as error:
        row["errors"].append(type(error).__name__)
    return row


def valid_candidate(finding):
    if (finding["rule_id"] != "no-observed-consumer" or finding["status"] != "candidate"
            or finding["severity"] != "note" or len(finding["sources"]) != 1):
        return False
    span = finding["sources"][0]
    start, end = span["start_byte"], span["end_byte"]
    return (span["path"] == ".env.example" and span["line"] == 1
            and 0 <= start < end <= len(SAMPLE) and SAMPLE[start:end].startswith(b"CW_PROBE"))


def score(rows, key):
    tp = sum(row["expected"] == row[key] == "candidate" for row in rows)
    fp = sum(row["expected"] == "clear" and row[key] == "candidate" for row in rows)
    fn = sum(row["expected"] == "candidate" and row[key] != "candidate" for row in rows)
    return {"true_positive_candidates": tp, "false_positive_candidates": fp, "missed_candidates": fn,
            "candidate_precision": tp / (tp + fp) if tp + fp else None,
            "candidate_recall": tp / (tp + fn) if tp + fn else None}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    reference_args = parser.add_mutually_exclusive_group(required=True)
    reference_args.add_argument("--compose", type=Path)
    reference_args.add_argument("--wsl-distro")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--fixture", default=FIXTURE)
    parser.add_argument("--protocol", default=PROTOCOL)
    args = parser.parse_args()
    for path in (args.fixture, args.protocol):
        subprocess.run(["git", "ls-files", "--error-unmatch", "--", path], cwd=ROOT, check=True,
                       stdout=subprocess.DEVNULL)
    frozen = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", args.fixture, args.protocol], cwd=ROOT, text=True,
    ).strip()
    if not frozen or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", args.fixture, args.protocol], cwd=ROOT).returncode:
        parser.error("Commit the frozen cases before running the scanner.")
    binary = args.binary.resolve(strict=True)
    fixture_bytes = (ROOT / args.fixture).read_bytes()
    fixture = json.loads(fixture_bytes)
    pins = json.loads((ROOT / "docs/semantics/oracle-versions.json").read_bytes())
    oracle = partial(native_reference, args.compose.resolve(strict=True)) if args.compose else partial(reference, args.wsl_distro)
    expected = pins["compose"] if args.compose else pins["compose_ubuntu_package"]
    with tempfile.TemporaryDirectory(prefix="cw-unused-source-") as directory:
        folder = Path(directory)
        version = oracle(folder, ["version", "--short"], {})
        build = version.stdout.decode("ascii").strip().removeprefix("v")
        if version.returncode or build != expected:
            parser.error("The pinned Docker Compose reference is required.")
        rows = [run_case(binary, oracle, case, folder / case["id"]) for case in fixture["cases"]]
    scored = [row for row in rows if row["expected"] != "unqualified"
              and row["oracle_uses_value"] == row["oracle_expected_uses_value"]]
    summary = {"cases": len(rows), "scored_cases": len(scored), "passed": not any(row["errors"] for row in rows),
               "metrics": {key: score(scored, key) for key in ("name_only", "interpolation_text", "scanner")}}
    result = {
        "schema_version": "configwitness-unused-source-holdout-receipt/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "fixture_commit": frozen, "platform": platform.platform(), "python": platform.python_version(),
        "fixture_sha256": hashlib.sha256(fixture_bytes).hexdigest(), "split": fixture["split"],
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "compose_build": build, **summary, "results": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary, indent=2))
    return int(not summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
