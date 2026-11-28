"""Rerun all frozen detection suites with a single Windows CLI and pinned references."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

from dataset_inventory import SUITES
from run import ROOT


RUNNERS = {
    "cw001-holdout": ("holdout", ()),
    "compose-cw004-holdout": ("compose_holdout", ()),
    "compose-cw004-followup": ("compose_holdout", (
        "--fixture", "benchmarks/fixtures/compose-cw004-followup.json",
        "--protocol", "benchmarks/fixtures/COMPOSE_CW004_FOLLOWUP.md",
    )),
    "multi-rule-holdout": ("multi_rule_holdout", ()),
    "drift-holdout": ("drift_holdout", ()),
    "coverage-holdout": ("coverage_holdout", ()),
    "settings-source-holdout": ("settings_source_holdout", ()),
    "socket-transport-holdout": ("socket_transport_holdout", ()),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--out-dir", required=True, type=Path)
    parser.add_argument("--wsl-distro", default=os.environ.get("CW_COMPOSE_WSL_DISTRO"))
    args = parser.parse_args()
    if not args.wsl_distro:
        parser.error("The pinned WSL Compose distro is required.")
    binary = args.binary.resolve(strict=True)
    root = args.out_dir.resolve()
    root.mkdir()
    child_env = dict(os.environ, CW_COMPOSE_WSL_DISTRO=args.wsl_distro)
    results = []
    for manifest, receipt, _ in SUITES:
        runner, extra = RUNNERS[manifest]
        output = root / f"{receipt}.json"
        command = [f"benchmarks/scripts/{runner}.py", "--binary", binary, "--out", output, *extra]
        with output.with_suffix(".log").open("wb") as log:
            try:
                result = subprocess.run([sys.executable, *command], cwd=ROOT, env=child_env,
                                        stdout=log, stderr=subprocess.STDOUT, timeout=180)
                code = result.returncode
            except subprocess.TimeoutExpired:
                code = None
        entry = {"suite": manifest, "exit_code": code, "receipt": output.name if output.is_file() else None}
        results.append(entry)
        print(json.dumps(entry), flush=True)
    (root / "exit-codes.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    if any(not result["receipt"] for result in results):
        return 2
    subprocess.check_call([
        sys.executable, "benchmarks/scripts/dataset_inventory.py", "--receipts", root,
        "--out", root / "dataset-inventory.json",
    ], cwd=ROOT)
    return 2 if any(result["exit_code"] for result in results) else 0


if __name__ == "__main__":
    raise SystemExit(main())
