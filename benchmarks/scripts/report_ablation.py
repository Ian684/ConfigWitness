"""Summarize paired scope and source-attribution ablations from the core example."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess

from run import ROOT, execute, measure, memory_total


def summarize(rows):
    cases = sorted({row["case"] for row in rows})
    full = {row["case"]: row["expected_status"] for row in rows if row["variant"] == "full"}
    summary = {}
    for variant in ("full", "no_scope", "no_provenance"):
        observations = [row for row in rows if row["variant"] == variant]
        case_summary = {}
        for case in cases:
            series = [row for row in observations if row["case"] == case]
            statuses = {row["status"] for row in series}
            verdict = series[0]["status"] if len(statuses) == 1 else "unstable"
            case_summary[case] = {
                **measure([{**row, "ok": True, "peak_rss_bytes": None} for row in series]),
                "status": verdict, "correct_status": len(statuses) == 1 and verdict == full[case],
                "source_exact": all(row["source_exact"] for row in series),
            }
        summary[variant] = {
            "correct_status": sum(case["correct_status"] for case in case_summary.values()),
            "source_exact": sum(case["source_exact"] for case in case_summary.values()),
            "cases": case_summary,
        }
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    process, data = execute(binary, [], ROOT)
    rows = [] if data is None else data
    summaries = summarize(rows)
    passed = (len(rows) == 90 and all(row["status"] == row["expected_status"] for row in rows)
              and summaries["full"]["correct_status"] == 6 and summaries["full"]["source_exact"] == 6
              and summaries["no_scope"]["correct_status"] == 4
              and summaries["no_provenance"]["correct_status"] == 6
              and summaries["no_provenance"]["source_exact"] == 0)
    receipt = {
        "schema_version": "configwitness-report-ablation/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "platform": {"os": platform.system(), "architecture": platform.machine(),
                     "processor": platform.processor(), "logical_cpus": os.cpu_count(),
                     "physical_memory_bytes": memory_total()},
        "scope_ablation": "Host and service keys share one project identity while input ranks stay fixed.",
        "provenance_ablation": "The resolver still runs. Only the candidate source lists in the experiment view are removed.",
        "process": process, "summary": summaries, "raw": rows, "evaluation_passed": passed,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({
        variant: {key: summary[key] for key in ("correct_status", "source_exact")}
        for variant, summary in summaries.items()
    }, indent=2))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
