"""Evaluate frozen, explicitly mapped CW008 drift against pinned Compose."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tempfile

from compose_holdout import reference
from holdout import metrics
from run import ROOT, memory_total


FIXTURE = "benchmarks/fixtures/drift-holdout.json"
PROTOCOL = "benchmarks/fixtures/DRIFT_HOLDOUT.md"
THRESHOLDS = {"precision": 0.90, "recall": 0.80}
SCANNER = ["coverage", "--root", ".", "--scenario", "base.json", "--compare-scenario", "head.json",
           "--drift-policy", "drift.json"]
REFERENCE = ["-p", "cw-drift-holdout", "config", "--format", "json"]
LITERAL = re.compile(r'^ {8}"([A-Z][A-Z0-9_]*)": ("(?:[^"\\]|\\.)*"),?$')
SERVICE = re.compile(r'^ {4}"([a-z-]+)": \{$')


def key(fields):
    return dict(zip(("scope", "owner", "name"), fields, strict=True))


def compose_file(case, side):
    profiled = case.get(f"{side}_profiled", ())
    services = {}
    for name, values in case[side].items():
        services[name] = {"image": "synthetic:test", "environment": values}
        if name in profiled:
            services[name]["profiles"] = ["optional"]
    return json.dumps({"services": services}, indent=2).encode("ascii")


def scenario(side):
    return {
        "schema_version": "configwitness-scenario/1", "id": side, "platform": "linux",
        "compose_files": [f"{side}.compose.json"], "env_files": [], "profiles": [],
        "versions": {"compose": "2.40.3"}, "assumptions": [], "secret_policy": "symbolic",
        "limits": {"files": 20, "bytes_per_file": 131072, "depth": 4},
    }


def outcome(left, right, allowed):
    if left is None or right is None:
        return "unknown"
    return "clear" if left == right or [left, right] in allowed else "defect"


def literal_locations(data):
    owner = ""
    located = {}
    flat = {}
    for index, line in enumerate(data.decode("ascii").splitlines(), 1):
        service = SERVICE.match(line)
        match = LITERAL.match(line)
        if service:
            owner = service.group(1)
        elif match:
            name, value = match.groups()
            located[owner, name] = index
            flat[name] = json.loads(value)
    return located, flat


def measure(binary, distro, root, case):
    root.mkdir()
    workspace = root / "workspace"
    workspace.mkdir()
    pair = case["pair"]
    allowed = case.get("allowed", [])
    row = {"case": case["id"], "family": case["family"], "frozen_oracle": case["oracle"],
           "expected": case["expected"], "supported": case["expected"] != "unknown",
           "oracle": None, "oracle_defect": None, "cir": "unknown", "errors": []}
    policy = {
        "schema_version": "configwitness-drift-policy/1", "base_scenario": "base", "head_scenario": "head",
        "pairs": [{"id": case["id"], "base": key(pair[0]), "head": key(pair[1]), "allowed": [
            {"base": {"type": "string", "value": left}, "head": {"type": "string", "value": right}}
            for left, right in allowed
        ]}],
    }
    (workspace / "drift.json").write_text(json.dumps(policy), encoding="ascii")
    data_by_path = {}
    expected_locations = set()
    flat_values = []
    oracle_values = []
    for side, (_, owner, name) in zip(("base", "head"), pair, strict=True):
        filename = f"{side}.compose.json"
        data = compose_file(case, side)
        data_by_path[filename] = data
        locations, flat = literal_locations(data)
        if (owner, name) in locations:
            expected_locations.add((filename, locations[owner, name]))
        flat_values.append(flat.get(name))
        (workspace / filename).write_bytes(data)
        (workspace / f"{side}.json").write_text(json.dumps(scenario(side)), encoding="ascii")
        oracle = root / side
        oracle.mkdir()
        (oracle / "compose.json").write_bytes(data)
        try:
            rendered = reference(distro, oracle, REFERENCE, {})
            row[f"{side}_reference_exit"] = rendered.returncode
            if rendered.returncode:
                row["errors"].append(f"{side}_reference_failed")
            else:
                services = json.loads(rendered.stdout)["services"]
                oracle_values.append(services.get(owner, {}).get("environment", {}).get(name))
        except (subprocess.TimeoutExpired, KeyError, ValueError):
            row["errors"].append(f"{side}_reference_unavailable")

    row["key_only"] = "clear" if all(value is not None for value in flat_values) else "defect"
    row["regex"] = outcome(*flat_values, allowed)
    if len(oracle_values) == 2:
        row["oracle"] = outcome(*oracle_values, allowed)
        if row["oracle"] != "unknown":
            row["oracle_defect"] = row["oracle"] == "defect"
        if row["oracle"] != case["oracle"]:
            row["errors"].append("reference_disagrees_with_frozen_label")
    row["expected_locations"] = sorted(expected_locations)
    try:
        scan = subprocess.run([binary, *SCANNER], cwd=workspace, capture_output=True, timeout=15)
        row["scan_exit"] = scan.returncode
        if scan.returncode:
            row["errors"].append("scan_failed")
            return row
        if any(value and value.startswith("cw-drift-synthetic-") and value.encode("ascii") in scan.stdout + scan.stderr
               for value in oracle_values):
            row["errors"].append("classified_value_in_output")
        comparison = json.loads(scan.stdout)["scenario_comparison"]
        findings = comparison["findings"]
        if comparison["declared_pairs"] != 1 or any(
            finding["rule"] != "CW008" or finding["rule_id"] != case["id"] for finding in findings
        ):
            row["errors"].append("unexpected_comparison")
        proven = [finding for finding in findings if finding["status"] == "proven_in_model"]
        row["cir"] = "defect" if proven else "unknown" if findings else "clear"
        locations = sorted({
            (span["path"], span["line"]) for finding in findings for span in finding["sources"]
            if span["path"] in data_by_path
            and 0 <= span["start_byte"] < span["end_byte"] <= len(data_by_path[span["path"]])
        })
        row["locations"] = locations
        row["source_exact"] = len(locations) == 2 and set(locations) == expected_locations if proven else None
        if row["cir"] != case["expected"]:
            row["errors"].append("scanner_disagrees_with_frozen_outcome")
    except (subprocess.TimeoutExpired, KeyError, ValueError):
        row["errors"].append("scan_unavailable_or_invalid")
    return row


def summarize(rows):
    labeled = [row for row in rows if row["oracle_defect"] is not None]
    return {
        "cases": len(rows), "binary_labels": len(labeled),
        "scanner_unknown": sum(row["cir"] == "unknown" for row in rows),
        "metrics": {name: metrics(labeled, name) for name in ("key_only", "regex", "cir")} if labeled else {},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--wsl-distro", default=os.environ.get("CW_COMPOSE_WSL_DISTRO"))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if not args.wsl_distro:
        parser.error("--wsl-distro or CW_COMPOSE_WSL_DISTRO is required")
    binary = args.binary.resolve(strict=True)
    frozen = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", FIXTURE, PROTOCOL], cwd=ROOT, text=True,
    ).strip()
    if not frozen or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", FIXTURE, PROTOCOL], cwd=ROOT).returncode:
        parser.error("Commit the frozen fixtures and protocol before evaluation.")
    fixture = (ROOT / FIXTURE).read_bytes()
    cases = json.loads(fixture)
    pins = json.loads((ROOT / "docs/semantics/oracle-versions.json").read_bytes())
    rows = []
    with tempfile.TemporaryDirectory(prefix="cw-drift-holdout-") as directory:
        root = Path(directory)
        version = reference(args.wsl_distro, root, ["version", "--short"], {})
        build = version.stdout.decode("utf-8", errors="replace").strip().removeprefix("v")
        if version.returncode == 0 and build == pins["compose_ubuntu_package"]:
            rows = [measure(binary, args.wsl_distro, root / case["id"], case) for case in cases]
    supported = summarize([row for row in rows if row["supported"]])
    quality = supported["metrics"].get("cir", {})
    complete = len(rows) == len(cases) and all(not row["errors"] for row in rows)
    exact = all(row.get("source_exact") is True for row in rows if row["cir"] == "defect")
    passed = (complete and exact and (quality.get("precision") or 0) >= THRESHOLDS["precision"]
              and (quality.get("recall") or 0) >= THRESHOLDS["recall"])
    result = {
        "schema_version": "configwitness-drift-holdout-receipt/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": {"os": platform.system(), "release": platform.release(),
                     "architecture": platform.machine(), "processor": platform.processor(),
                     "logical_cpus": os.cpu_count(), "physical_memory_bytes": memory_total()},
        "python": platform.python_version(), "compose_build": build, "reference_version_exit": version.returncode,
        "fixture_commit": frozen, "fixture_sha256": hashlib.sha256(fixture).hexdigest(),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "thresholds": THRESHOLDS,
        "commands": {"scanner": ["configwitness", *SCANNER], "reference": ["docker", "compose", *REFERENCE]},
        "complete": complete, "source_exact": exact, "passed": passed,
        "all": summarize(rows), "supported": supported,
        "families": {name: summarize([row for row in rows if row["family"] == name])
                     for name in sorted({case["family"] for case in cases})},
        "cases": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "complete": complete, "source_exact": exact, "supported": supported}, indent=2))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
