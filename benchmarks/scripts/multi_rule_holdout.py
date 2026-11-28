"""Score three frozen setting contracts with independent Compose rendering."""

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

from compose_holdout import ROOT, reference
from holdout import metrics


FIXTURE = ROOT / "benchmarks/fixtures/multi-rule-holdout.json"
NAMES = re.compile(rb'"([A-Z_]+)"\s*:\s*("(?:[^"\\]|\\.)*")')
CODES = {"cache-namespace": "CW005", "queue-format": "CW006", "transport-encoding": "CW007"}
REQUIRED = {"cache-namespace": {"CACHE_NS"}, "queue-format": {"QUEUE_MODE", "PAYLOAD_FORMAT", "QUEUE_BRIDGE"},
            "transport-encoding": {"ENCODING", "FRAMING"}}


def violates(family, api, worker):
    if family == "cache-namespace":
        return api.get("CACHE_NS") != worker.get("CACHE_NS")
    if family == "queue-format":
        return (api.get("QUEUE_MODE") == "live" and api.get("PAYLOAD_FORMAT") not in ("json", "msgpack")
                and worker.get("QUEUE_BRIDGE") != "compat")
    return (api.get("ENCODING"), api.get("FRAMING")) != (worker.get("ENCODING"), worker.get("FRAMING"))


def key(owner, name):
    return {"kind": "key", "key": {"scope": "service", "owner": owner, "name": name}}


def scalar(value):
    return {"type": "string", "value": value}


def equals(left, right):
    return {"op": "compare", "operation": "equal", "left": left, "right": right}


def rules(family):
    rule = {"id": family, "code": CODES[family], "severity": "warning"}
    if family == "cache-namespace":
        rule["requires"] = equals(key("api", "CACHE_NS"), key("worker", "CACHE_NS"))
    elif family == "queue-format":
        rule["when"] = equals(key("api", "QUEUE_MODE"), {"kind": "literal", "value": scalar("live")})
        rule["requires"] = {"op": "or", "terms": [
            {"op": "one_of", "value": key("api", "PAYLOAD_FORMAT"),
             "allowed": [scalar("json"), scalar("msgpack")]},
            equals(key("worker", "QUEUE_BRIDGE"), {"kind": "literal", "value": scalar("compat")}),
        ]}
    else:
        rule["requires"] = {"op": "and", "terms": [
            equals(key("api", name), key("worker", name)) for name in ("ENCODING", "FRAMING")
        ]}
    return {"schema_version": "configwitness-rules/1", "rules": [rule]}


def render_fixture(folder, case):
    compose = json.dumps({"services": {service: {"image": "fixture:synthetic", "environment": case[service]}
                                      for service in ("api", "worker")}}, indent=2).encode("ascii")
    (folder / "compose.json").write_bytes(compose)
    (folder / "rules.json").write_text(json.dumps(rules(case["family"])), encoding="ascii")
    (folder / "scenario.json").write_text(json.dumps({
        "schema_version": "configwitness-scenario/1", "id": "multi-rule-holdout", "platform": "linux",
        "compose_files": ["compose.json"], "env_files": [], "profiles": [], "versions": {"compose": "2.40.3"},
        "assumptions": [], "limits": {"files": 20, "bytes_per_file": 131072, "depth": 4}, "secret_policy": "symbolic",
    }), encoding="ascii")
    return compose


def evaluate(binary, distro, case, folder):
    family = case["family"]
    raw = render_fixture(folder, case)
    flat = {name.decode("ascii"): json.loads(value) for name, value in NAMES.findall(raw)}
    row = {"case": case["id"], "family": family, "rule": CODES[family], "supported": case["supported"],
           "frozen_defect": case["oracle_defect"], "oracle_defect": None,
           "key_only": "clear" if REQUIRED[family] <= flat.keys() else "defect",
           "regex": "defect" if violates(family, flat, flat) else "clear", "cir": "unknown", "errors": []}
    try:
        rendered = reference(distro, folder, ["-p", "cw-multi-rule-holdout", "config", "--format", "json"], {})
        row["reference_exit"] = rendered.returncode
        if rendered.returncode:
            row["errors"].append("reference_failed")
        else:
            services = json.loads(rendered.stdout)["services"]
            inputs = {service: services[service]["environment"] for service in ("api", "worker")}
            row["rendered_environment"] = inputs
            row["oracle_defect"] = violates(family, inputs["api"], inputs["worker"])
            if row["oracle_defect"] != row["frozen_defect"]:
                row["errors"].append("reference_disagrees_with_frozen_label")
    except (subprocess.TimeoutExpired, KeyError, ValueError):
        row["errors"].append("reference_unavailable_or_invalid")

    try:
        scanned = subprocess.run([binary, "scan", ".", "--scenario", "scenario.json", "--rules", "rules.json",
                                  "--format", "json", "--fail-on", "never"], cwd=folder, capture_output=True, timeout=15)
        row["scan_exit"] = scanned.returncode
        if scanned.returncode:
            row["errors"].append("scan_failed")
            return row
        report = json.loads(scanned.stdout)
        findings = [item for item in report["findings"] if item["rule"] == row["rule"] and item["rule_id"] == family]
        proven = [item for item in findings if item["status"] == "proven_in_model"]
        row["cir"] = "defect" if proven else ("unknown" if findings or report["issues"] else "clear")
        row["issues"] = [{"kind": issue["kind"], "path": issue["path"]} for issue in report["issues"]]
        row["findings"] = findings
        expected_lines = [index for index, line in enumerate(raw.splitlines(), 1) if NAMES.search(line)]
        covered_lines = {span["line"] for item in proven for span in item["sources"]
                         if span["path"] == "compose.json" and 0 <= span["start_byte"] < span["end_byte"] <= len(raw)}
        row["expected_evidence_lines"] = expected_lines
        row["covered_evidence_lines"] = sorted(covered_lines)
        row["source_exact"] = covered_lines == set(expected_lines) if proven else None
    except (subprocess.TimeoutExpired, KeyError, ValueError):
        row["errors"].append("scan_unavailable_or_invalid")
    return row


def summarize(rows):
    agreed = [row for row in rows if row["oracle_defect"] == row["frozen_defect"] and not row["errors"]]
    return {"cases": len(rows), "agreed": len(agreed),
            "metrics": {mode: metrics(agreed, mode) for mode in ("key_only", "regex", "cir")} if agreed else {}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--wsl-distro", default=os.environ.get("CW_COMPOSE_WSL_DISTRO"))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if not args.wsl_distro:
        parser.error("--wsl-distro or CW_COMPOSE_WSL_DISTRO is required")
    binary = args.binary.resolve(strict=True)
    fixture_path = FIXTURE.relative_to(ROOT).as_posix()
    fixture_commit = subprocess.check_output([
        "git", "log", "-1", "--format=%H", "--", fixture_path,
    ], cwd=ROOT, text=True).strip()
    if not fixture_commit or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", fixture_path], cwd=ROOT).returncode:
        parser.error("Commit the frozen fixture before evaluation and retain the original labels.")
    pinned = FIXTURE.read_bytes()
    fixture = json.loads(pinned)
    with tempfile.TemporaryDirectory(prefix="cw-multirule-holdout-") as directory:
        root = Path(directory)
        version = reference(args.wsl_distro, root, ["version", "--short"], {})
        build = version.stdout.decode("utf-8", errors="replace").strip().removeprefix("v")
        rows = []
        if version.returncode == 0 and build == fixture["compose_version"]:
            for case in fixture["cases"]:
                folder = root / case["id"]
                folder.mkdir()
                rows.append(evaluate(binary, args.wsl_distro, case, folder))

    summary = {"all": summarize(rows), "supported": summarize([row for row in rows if row["supported"]]),
               "families": {family: summarize([row for row in rows if row["family"] == family]) for family in CODES}}
    threshold = fixture["thresholds"]
    quality = summary["supported"]["metrics"].get("cir", {})
    complete = len(rows) == len(fixture["cases"]) and all(not row["errors"] for row in rows)
    exact = all(row["source_exact"] for row in rows if row["cir"] == "defect")
    unsupported_retained = all(row["cir"] == "unknown" for row in rows if not row["supported"])
    passed = (complete and exact and unsupported_retained
              and (quality.get("precision") or 0) >= threshold["precision"]
              and (quality.get("recall") or 0) >= threshold["recall"])
    receipt = {
        "schema_version": "configwitness-multi-rule-holdout-receipt/1", "compose_build": build,
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"), "platform": platform.platform(),
        "python": platform.python_version(), "fixture_sha256": hashlib.sha256(pinned).hexdigest(),
        "fixture_commit": fixture_commit,
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "thresholds": threshold,
        "commands": {"reference": "docker compose config --format json",
                     "scanner": "configwitness scan . --scenario scenario.json --rules rules.json --format json --fail-on never"},
        "complete": complete, "source_exact": exact, "unsupported_retained": unsupported_retained,
        "passed": passed, "summary": summary, "cases": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "complete": complete, "source_exact": exact,
                      "unsupported_retained": unsupported_retained, "supported": summary["supported"]}, indent=2))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
