"""Collect paired core resolver timings from the dependency_updates example."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess

from run import ROOT, TIME_LIMIT_SECONDS, execute, measure, memory_total


def summarize(rows, repetitions):
    groups = {}
    for row in rows:
        name = f"{row['keys']}-keys-{row['references']}-refs-{row['edit']}"
        groups.setdefault(name, []).append(row)
    assert len(groups) == 12
    summary = {}
    for name, group in groups.items():
        assert sorted(row["repetition"] for row in group) == list(range(repetitions))
        record = {}
        for mode in ("full", "incremental"):
            record[mode] = measure([
                {"elapsed_s": row[f"{mode}_seconds"], "ok": True, "peak_rss_bytes": None}
                for row in group
            ])
        full_median = record["full"]["median_s"]
        record["incremental_to_full_median"] = record["incremental"]["median_s"] / full_median if full_median else None
        record["evaluated_keys"] = group[0]["evaluated_keys"]
        record["links"] = group[0]["links"]
        summary[name] = record
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="Release dependency_updates example executable")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--repetitions", type=int, choices=range(5, 31), default=5)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    process, rows = execute(binary, [str(args.repetitions)], ROOT)
    summaries = {} if rows is None else summarize(rows, args.repetitions)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    receipt = {
        "schema_version": "configwitness-incremental-benchmark/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": {"os": platform.system(), "release": platform.release(), "architecture": platform.machine(),
                     "processor": platform.processor(), "logical_cpus": os.cpu_count(),
                     "physical_memory_bytes": memory_total()},
        "source_commit": revision, "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "repetitions": args.repetitions, "timeout_seconds": TIME_LIMIT_SECONDS,
        "comparison": "Paired core resolver runs in alternating order. Setup and equality checks are outside timing.",
        "memory_method": "Whole example process peak working set sampled every 5 ms on Windows",
        "process": process, "summary": summaries, "raw": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    for name, group in summaries.items():
        print(
            f"{name}: {group['evaluated_keys']} evaluated keys, "
            f"full {group['full']['median_s'] * 1000:.2f} ms, "
            f"incremental {group['incremental']['median_s'] * 1000:.2f} ms"
        )
    return int(rows is None)


if __name__ == "__main__":
    raise SystemExit(main())
