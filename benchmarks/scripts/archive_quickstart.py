"""Time verified archive quickstarts from fresh extracted workspaces."""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import socket
import subprocess
import sys

from run import ROOT, measure, memory_total


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--require-isolated-network", action="store_true")
    parser.add_argument("--verify-bundled-fixture", action="store_true")
    parser.add_argument("--verify-sdk", action="store_true")
    parser.add_argument("--verify-docs", action="store_true")
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    interfaces = sorted({name for _, name in socket.if_nameindex()}) if sys.platform == "linux" else None
    isolated = interfaces == ["lo"]
    if args.require_isolated_network and not isolated:
        parser.error("Run this check in a Linux network namespace with only loopback")

    rows = []
    command = [sys.executable, ROOT / "scripts" / "verify_archive.py", "--archive", archive]
    if args.verify_bundled_fixture:
        command.append("--verify-bundled-fixture")
    if args.verify_sdk:
        command.append("--verify-sdk")
    if args.verify_docs:
        command.append("--verify-docs")
    for repetition in range(5):
        try:
            checked = subprocess.run(command, cwd=ROOT, capture_output=True, timeout=60)
        except subprocess.TimeoutExpired:
            rows.append({"repeat": repetition, "ok": False, "elapsed_s": None,
                         "peak_rss_bytes": None, "timeout": True})
            continue
        if checked.returncode:
            print(checked.stderr.decode("utf-8", errors="replace"), file=sys.stderr)
            rows.append({"repeat": repetition, "ok": False, "elapsed_s": None,
                         "peak_rss_bytes": None, "exit_code": checked.returncode})
            continue
        result = json.loads(checked.stdout)
        rows.append({
            **result, "repeat": repetition, "ok": result["status"] == "verified",
            "elapsed_s": result["first_diagnostic_seconds"], "peak_rss_bytes": None,
        })
    summary = measure(rows)
    identity = {(row["sha256"], row["binary_sha256"], row["doctor"]) for row in rows if row["ok"]}
    passed = (summary["failed"] == 0 and len(identity) == 1 and summary["p95_nearest_rank_s"] <= 60)
    result = {
        "schema_version": "configwitness-archive-quickstart/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "platform": {"os": platform.system(), "release": platform.release(), "architecture": platform.machine(),
                     "processor": platform.processor(), "logical_cpus": os.cpu_count(),
                     "physical_memory_bytes": memory_total()},
        "python": platform.python_version(),
        "network_interfaces": interfaces, "isolated_network_verified": isolated,
        "scope": "Archive extraction through first source-backed diagnostic in the "
                 + ("bundled fixture" if args.verify_bundled_fixture or args.verify_sdk else "generated fixture"),
        "summary": summary, "goal_s": 60, "passed": passed, "raw": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "isolated_network_verified": isolated, "summary": summary}, indent=2))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
