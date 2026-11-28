"""Compare CW010 with frozen labels and independent unittest execution."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform
import re
import subprocess
import tempfile
import unittest

from holdout import metrics
from run import ROOT


FIXTURE = "benchmarks/fixtures/coverage-holdout.json"
PROTOCOL = "benchmarks/fixtures/COVERAGE_HOLDOUT.md"
COMMAND = ["coverage", "--root", ".", "--observations", "evidence.json"]
EVENT_LOG = "events.log"
STATUS = {"complete": "proven_in_model", "partial": "inconclusive", "absent": "inconclusive"}


class Combination(unittest.TestCase):
    def __init__(self, name, action):
        super().__init__()
        self.name = name
        self.action = action
        self.entered = False

    def runTest(self):
        if self.action == "skip":
            self.skipTest("synthetic precondition")
        self.entered = True
        if self.action == "failure":
            self.fail("synthetic assertion after entry")
        if self.action == "error":
            raise RuntimeError("synthetic exception after entry")
        self.assertEqual(self.action, "pass")


class Execution(unittest.TestResult):
    def __init__(self):
        super().__init__()
        self.events = {}

    def addSuccess(self, test):
        super().addSuccess(test)
        self.events[test.name] = ("success", test.entered)

    def addFailure(self, test, err):
        super().addFailure(test, err)
        self.events[test.name] = ("failure", test.entered)

    def addError(self, test, err):
        super().addError(test, err)
        self.events[test.name] = ("error", test.entered)

    def addSkip(self, test, reason):
        super().addSkip(test, reason)
        self.events[test.name] = ("skip", test.entered)


def run_plan(case, workspace):
    result = Execution()
    suite = unittest.TestSuite(Combination(name, case["defined"][name]) for name in case["selected"])
    suite.run(result)
    assert result.testsRun == len(case["selected"]) and list(result.events) == case["selected"]
    for name, (event, entered) in result.events.items():
        action = case["defined"][name]
        assert event == ("success" if action == "pass" else action)
        assert entered == (action != "skip")

    receipt = case["receipt"]
    required = set(case["expected"])
    executed = {name for name, (_, entered) in result.events.items() if entered}
    skipped = {name for name, (event, _) in result.events.items() if event == "skip"}
    if receipt == "absent":
        return result.events, None, b"", {
            "count": None, "gaps": dict.fromkeys(case["expected"], STATUS[receipt]), "skip_sources": [],
        }

    observations = []
    log = bytearray()
    for line, (name, (event, entered)) in enumerate(result.events.items(), 1):
        record = f"{event} {name}".encode("ascii")
        span = {"path": EVENT_LOG, "revision": None, "start_byte": len(log), "end_byte": len(log) + len(record),
                "line": line, "column": 1}
        log.extend(record + b"\n")
        outcome = "passed" if event == "success" else "failed" if entered else "skipped"
        observations.append({"id": name, "outcome": outcome, "source": span})
    (workspace / EVENT_LOG).write_bytes(log)
    return result.events, observations, bytes(log), {
        "count": len(required & executed), "gaps": dict.fromkeys(sorted(required - executed), STATUS[receipt]),
        "skip_sources": sorted(required & skipped),
    }


def measure(binary, case, workspace):
    workspace.mkdir()
    events, observations, log, oracle = run_plan(case, workspace)
    visible = set(re.findall(rb"^\w+ ([A-Za-z0-9._-]+)$", log, flags=re.MULTILINE))
    expected = case["expected"]
    complete = case["receipt"] == "complete"
    evidence = {"schema_version": "configwitness-coverage-evidence/1", "scenario_id": "workspace",
                "expected": expected, "complete": complete, "observations": observations}
    (workspace / "evidence.json").write_text(json.dumps(evidence), encoding="ascii")
    row = {"case": case["id"], "evidence": evidence, "runner_events": events,
           "frozen_label": case["label"], "oracle": oracle, "cir": "unknown", "errors": [],
           "oracle_defect": (None if "inconclusive" in oracle["gaps"].values() else bool(oracle["gaps"])),
           "key_only": "clear" if all(name in case["defined"] for name in expected) else "defect",
           "regex": "clear" if all(name.encode("ascii") in visible for name in expected) else "defect"}
    if oracle != case["label"]:
        row["errors"].append("runner_disagrees_with_frozen_label")
    try:
        scan = subprocess.run([binary, *COMMAND], cwd=workspace, capture_output=True, timeout=15)
        row["scan_exit"] = scan.returncode
        if scan.returncode != 0:
            row["errors"].append("scan_failed")
            return row
        report = json.loads(scan.stdout)
        observed = report["observations"]
        findings = observed["findings"]
        row["scanner"] = observed
        gaps = {item["rule_id"]: item["status"] for item in findings}
        row["cir"] = ("defect" if "proven_in_model" in gaps.values() else "unknown" if gaps else "clear")
        ranges = {item["id"]: item["source"] for item in observations or []}
        for finding in findings:
            name = finding["rule_id"]
            sources = finding["sources"]
            if name in oracle["skip_sources"]:
                span = ranges[name]
                if sources != [span] or log[span["start_byte"]:span["end_byte"]] != f"skip {name}".encode("ascii"):
                    row["errors"].append("incorrect_skip_evidence")
            elif sources:
                row["errors"].append("unexpected_sources")
        if (gaps != oracle["gaps"] or len(gaps) != len(findings) or
                any(item["rule"] != "CW010" for item in findings) or
                observed["expected_combinations"] != len(expected) or observed["complete"] is not complete or
                observed["executed_combinations"] != oracle["count"] or
                report["observed_test_coverage"] != oracle["count"]):
            row["errors"].append("scanner_disagrees_with_runner")
    except (subprocess.TimeoutExpired, ValueError, KeyError, TypeError) as error:
        row["errors"].append(type(error).__name__)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    frozen = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", FIXTURE, PROTOCOL], cwd=ROOT, text=True,
    ).strip()
    if not frozen or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", FIXTURE, PROTOCOL], cwd=ROOT).returncode:
        parser.error("Commit the frozen fixtures and protocol before evaluation.")
    fixture = (ROOT / FIXTURE).read_bytes()
    cases = json.loads(fixture)["cases"]
    with tempfile.TemporaryDirectory(prefix="cw-coverage-holdout-") as directory:
        rows = [measure(binary, case, Path(directory) / case["id"]) for case in cases]
    labeled = [row for row in rows if row["oracle_defect"] is not None]
    summary = {"cases": len(rows), "binary_labels": len(labeled),
               "inconclusive": len(rows) - len(labeled),
               "metrics": {key: metrics(labeled, key) for key in ("key_only", "regex", "cir")},
               "passed": all(not row["errors"] for row in rows)}
    result = {"schema_version": "configwitness-coverage-holdout-receipt/1",
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "platform": {"os": platform.system(), "release": platform.release(), "architecture": platform.machine()},
              "python": platform.python_version(), "fixture_commit": frozen,
              "fixture_blob_sha256": hashlib.sha256(subprocess.check_output(
                  ["git", "show", f"{frozen}:{FIXTURE}"], cwd=ROOT,
              )).hexdigest(),
              "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "scanner_command": ["configwitness", *COMMAND], **summary, "results": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary, indent=2))
    return int(not summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
