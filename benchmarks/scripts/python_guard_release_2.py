"""Run the second frozen CW001 guarded-read set with the set 1 observation method."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform
import re
import subprocess
import tempfile

from holdout import ROOT, metrics
from run import memory_total
import python_guard_holdout as method


FIXTURE = "benchmarks/fixtures/python-guard-release-2.json"
PROTOCOL = "benchmarks/fixtures/PYTHON_GUARD_RELEASE_2.md"
SCRIPT = "benchmarks/scripts/python_guard_release_2.py"
SHARED = "benchmarks/scripts/python_guard_holdout.py"
# Also match a bare subscript from `from os import environ`.
method.RAW_READ = re.compile(rb"\benviron\[(['\"])([A-Z_]+)\1\]")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    freeze = subprocess.check_output(["git", "log", "--diff-filter=A", "--format=%H", "--", FIXTURE],
                                     cwd=ROOT, text=True, timeout=15).strip()
    if not freeze or subprocess.run(["git", "diff", "--quiet", freeze, "--", FIXTURE, PROTOCOL, SCRIPT, SHARED],
                                    cwd=ROOT, timeout=15).returncode:
        parser.error("Use the frozen protocol, case manifest and evaluator.")
    data = (ROOT / FIXTURE).read_bytes()
    fixture = json.loads(data)
    if platform.system() != "Windows" or platform.python_version() != fixture["python"]:
        parser.error("Use the frozen Windows CPython build.")
    rows = []
    with tempfile.TemporaryDirectory(prefix="cw-python-guard-2-") as scratch:
        for case in fixture["cases"]:
            directory = Path(scratch) / case["id"]
            directory.mkdir()
            source = fixture["programs"][case["family"]].encode("ascii")
            rows.append(method.observe(binary, source, case, directory))
    modes = ("key_only", "regex", "cir")
    summary = {"cases": len(rows), "passed": sum(row["passed"] for row in rows),
               "metrics": {name: metrics(rows, name) for name in modes},
               "by_family": {family: {name: metrics([r for r in rows if r["family"] == family], name) for name in modes}
                             for family in fixture["programs"]}}
    result = {"schema_version": "configwitness-python-guard-holdout/1", "fixture_commit": freeze,
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "fixture_sha256": hashlib.sha256(data).hexdigest(), "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "python": platform.python_version(), "scanner_command": method.SCAN,
              "host": {"os": platform.platform(), "processor": platform.processor(), "memory_bytes": memory_total()},
              "summary": summary, "cases": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary))
    return int(summary["cases"] != summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
