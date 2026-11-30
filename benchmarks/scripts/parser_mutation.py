"""Measure a reproducible, bounded mutation run over the parser seed corpus."""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import time

from run import ROOT, memory_total


PARSERS = {"compose-dotenv", "compose-yaml", "dockerfile", "python-env", "json", "yaml", "toml", "junit"}
TIMEOUT_SECONDS = 180
COMMAND = [
    "cargo", "test", "--locked", "--offline", "-p", "configwitness-core", "--test", "robustness",
    "parser_source_spans_slice_the_original_utf8_input", "--", "--exact", "--nocapture",
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=10_000)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.rounds <= 100_000:
        parser.error("--rounds must be between 1 and 100000 per parser")
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    rust = subprocess.check_output(["rustc", "--version"], cwd=ROOT, text=True).strip()
    env = {**os.environ, "CW_PARSER_MUTATION_ROUNDS": str(args.rounds)}
    started = time.perf_counter()
    try:
        result = subprocess.run(
            COMMAND, cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8",
            errors="replace", timeout=TIMEOUT_SECONDS,
        )
        exit_code = result.returncode
        stdout = result.stdout
        if exit_code:
            print(result.stdout + result.stderr, end="")
    except subprocess.TimeoutExpired as error:
        exit_code = None
        stdout = (error.stdout or b"").decode("utf-8", errors="replace")
    elapsed = time.perf_counter() - started
    rows = [
        {"parser": name, "seed_hex": seed, "mutations": int(total), "with_primary_spans": int(spans)}
        for name, seed, total, spans in re.findall(
            r"parser_mutation ([a-z-]+) ([0-9a-f]{16}) (\d+) (\d+)$", stdout, re.MULTILINE
        )
    ]
    passed = (
        exit_code == 0
        and len(rows) == len(PARSERS)
        and {row["parser"] for row in rows} == PARSERS
        and all(0 < row["with_primary_spans"] <= row["mutations"] == args.rounds for row in rows)
        and len({row["seed_hex"] for row in rows}) == 1
    )
    receipt = {
        "schema_version": "configwitness-parser-mutation/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "source_commit": revision,
        "platform": {"os": platform.system(), "release": platform.release(),
                     "architecture": platform.machine(), "processor": platform.processor(),
                     "logical_cpus": os.cpu_count(), "physical_memory_bytes": memory_total()},
        "rust": rust, "python": platform.python_version(),
        "command": COMMAND, "rounds_per_parser": args.rounds,
        "elapsed_s": elapsed, "timeout_seconds": TIMEOUT_SECONDS,
        "timed_out": exit_code is None, "exit_code": exit_code, "passed": passed, "raw": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "elapsed_s": elapsed, "parsers": rows}, indent=2))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
