"""Score CW008 drift when each side's value arrives through a different Compose route."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform
import re
import subprocess
import tempfile

from contract_release import reference, version
from drift_holdout import key, outcome
from holdout import ROOT, metrics


FIXTURE = "benchmarks/fixtures/drift-release-1.json"
SHARED = ("benchmarks/scripts/drift_holdout.py", "benchmarks/scripts/contract_release.py")
SCANNER = ["coverage", "--root", ".", "--scenario", "base.json", "--compare-scenario", "head.json",
           "--drift-policy", "drift.json"]
PAIRS = re.compile(rb'"?([A-Z_]+)"?\s*[:=]\s*"?([^"\n,\]}]*)')
NAMES = ("compose.json", "override.json")


def write_side(workspace, name, data):
    files = [f"{name}.{suffix}" for suffix in NAMES[:len(data["compose"])]]
    raw = {path: text.encode("ascii") for path, text in zip(files, data["compose"])}
    raw.update({path: text.encode("ascii") for path, text in data["env_files"].items()})
    for path, content in raw.items():
        (workspace / path).write_bytes(content)
    scenario = {"schema_version": "configwitness-scenario/1", "id": name, "platform": "linux",
                "compose_files": files, "env_files": list(data["env_files"]), "profiles": [],
                "versions": {"compose": "2.40.3"}, "assumptions": [], "secret_policy": "symbolic",
                "limits": {"files": 20, "bytes_per_file": 131072, "depth": 4}}
    if data["host"]:
        bindings = [{"key": {"scope": "host_interpolation", "owner": name, "name": variable},
                     "value": {"state": "missing"} if value is None else
                     {"state": "known", "value": {"type": "string", "value": value}}}
                    for variable, value in data["host"].items()]
        (workspace / f"{name}.metadata.json").write_text(json.dumps(
            {"schema_version": "configwitness-environment/1", "bindings": bindings}), encoding="ascii")
        scenario["environment_ref"] = f"{name}.metadata.json"
    (workspace / f"{name}.json").write_text(json.dumps(scenario), encoding="ascii")
    return files, raw


def flat_value(raw, name):
    found = None
    for content in raw.values():
        for variable, value in PAIRS.findall(content):
            if variable.decode("ascii") == name:
                found = value.decode("ascii")
    return found


def measure(binary, compose, distro, root, case):
    workspace = root / "workspace"
    workspace.mkdir(parents=True)
    allowed = case.get("allowed", [])
    row = {"case": case["id"], "mechanism": case["mechanism"], "frozen_oracle": case["oracle"],
           "expected": case["expected"], "supported": case["expected"] != "unknown",
           "oracle": None, "oracle_defect": None, "cir": "unknown", "errors": []}
    policy = {"schema_version": "configwitness-drift-policy/1", "base_scenario": "base", "head_scenario": "head",
              "pairs": [{"id": case["id"], "base": key(case["pair"][0]), "head": key(case["pair"][1]), "allowed": [
                  {"base": {"type": "string", "value": left}, "head": {"type": "string", "value": right}}
                  for left, right in allowed]}]}
    (workspace / "drift.json").write_text(json.dumps(policy), encoding="ascii")
    raw_all, flat, rendered_values = {}, [], []
    for side, (_, owner, name) in zip(("base", "head"), case["pair"], strict=True):
        files, raw = write_side(workspace, side, case[side])
        raw_all.update(raw)
        flat.append(flat_value(raw, name))
        oracle = root / side
        oracle.mkdir()
        for path, content in raw.items():
            (oracle / path).write_bytes(content)
        host = {variable: value for variable, value in case[side]["host"].items() if value is not None}
        rendered = reference(compose, distro, oracle, files, host)
        row[f"{side}_reference_exit"] = rendered.returncode
        if rendered.returncode:
            row["errors"].append(f"{side}_reference_failed")
            continue
        services = json.loads(rendered.stdout)["services"]
        rendered_values.append(services.get(owner, {}).get("environment", {}).get(name))
    row["rendered_values"] = rendered_values
    row["key_only"] = "clear" if all(value is not None for value in flat) else "defect"
    row["regex"] = outcome(*flat, allowed)
    if len(rendered_values) == 2:
        row["oracle"] = outcome(*rendered_values, allowed)
        if row["oracle"] != "unknown":
            row["oracle_defect"] = row["oracle"] == "defect"
        if row["oracle"] != case["oracle"]:
            row["errors"].append("reference_disagrees_with_frozen_label")
    scan = subprocess.run([binary, *SCANNER], cwd=workspace, capture_output=True, timeout=15)
    row["scan_exit"] = scan.returncode
    if scan.returncode:
        row["errors"].append("scan_failed")
        row["scan_stderr"] = scan.stderr.decode("utf-8", errors="replace")[-400:]
        return row
    comparison = json.loads(scan.stdout)["scenario_comparison"]
    findings = comparison["findings"]
    if comparison["declared_pairs"] != 1 or any(
            finding["rule"] != "CW008" or finding["rule_id"] != case["id"] for finding in findings):
        row["errors"].append("unexpected_comparison")
    proven = [finding for finding in findings if finding["status"] == "proven_in_model"]
    row["cir"] = "defect" if proven else "unknown" if findings else "clear"
    row["findings"] = findings
    covered = sorted({(span["path"], span["line"]) for finding in proven for span in finding["sources"]
                      if span["path"] in raw_all
                      and 0 <= span["start_byte"] < span["end_byte"] <= len(raw_all[span["path"]])})
    row["covered_evidence"] = covered
    row["source_exact"] = {tuple(item) for item in case.get("evidence", [])} <= set(covered) if proven else None
    if row["cir"] != case["expected"]:
        row["errors"].append("scanner_disagrees_with_frozen_outcome")
    return row


def summarize(rows):
    labeled = [row for row in rows if row["oracle_defect"] is not None]
    return {"cases": len(rows), "binary_labels": len(labeled),
            "scanner_unknown": sum(row["cir"] == "unknown" for row in rows),
            "metrics": {name: metrics(labeled, name) for name in ("key_only", "regex", "cir")} if labeled else {}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--compose", type=Path)
    group.add_argument("--wsl-distro")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    compose = args.compose.resolve(strict=True) if args.compose else None
    freeze = subprocess.check_output(["git", "log", "--diff-filter=A", "--format=%H", "--", FIXTURE],
                                     cwd=ROOT, text=True, timeout=15).strip()
    if not freeze or subprocess.run(["git", "diff", "--quiet", freeze, "--", FIXTURE, *SHARED],
                                    cwd=ROOT, timeout=15).returncode:
        parser.error("Use the frozen case manifest and shared evaluator modules.")
    pinned = (ROOT / FIXTURE).read_bytes()
    fixture = json.loads(pinned)
    with tempfile.TemporaryDirectory(prefix="cw-drift-release-") as directory:
        root = Path(directory)
        build = version(compose, args.wsl_distro, root)
        if not build.startswith(fixture["compose_version"]):
            parser.error(f"Compose {fixture['compose_version']} is required, found {build!r}.")
        rows = [measure(binary, compose, args.wsl_distro, root / case["id"], case) for case in fixture["cases"]]
    supported = summarize([row for row in rows if row["supported"]])
    quality = supported["metrics"].get("cir", {})
    complete = all(not row["errors"] for row in rows)
    exact = all(row["source_exact"] for row in rows if row["cir"] == "defect")
    threshold = fixture["thresholds"]
    passed = (complete and exact and (quality.get("precision") or 0) >= threshold["precision"]
              and (quality.get("recall") or 0) >= threshold["recall"])
    result = {"schema_version": "configwitness-drift-release-receipt/1", "compose_build": build,
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"), "platform": platform.platform(),
              "python": platform.python_version(), "fixture_commit": freeze,
              "fixture_sha256": hashlib.sha256(pinned).hexdigest(),
              "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
              "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "thresholds": threshold,
              "commands": {"scanner": ["configwitness", *SCANNER]}, "complete": complete, "source_exact": exact,
              "passed": passed, "all": summarize(rows), "supported": supported,
              "mechanisms": {name: summarize([row for row in rows if row["mechanism"] == name])
                             for name in dict.fromkeys(row["mechanism"] for row in rows)},
              "cases": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "complete": complete, "source_exact": exact, "supported": supported}))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
