"""Rerun every frozen evaluation set against one CLI binary and record one receipt.

Each set keeps its own evaluator, frozen manifest and reference. This script only
runs them in sequence, stores each set's receipt next to the matrix receipt, and
compares each exit code with the expected one. The two historical CW004 sets keep
a frozen label that the reference rejects, so they are expected to exit 2.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time

from holdout import ROOT

SCRIPTS = ROOT / "benchmarks/scripts"
FIX = "benchmarks/fixtures/"


def sets(compose, distro):
    native = ["--compose", str(compose)]
    wsl = ["--wsl-distro", distro]
    cw004 = lambda name, protocol: ["compose_holdout.py", "--fixture", FIX + name, "--protocol", FIX + protocol]
    return [
        ("CW001", "cw001-holdout", ["holdout.py"], [[]], 0),
        ("CW001", "python-guard-release-1", ["python_guard_holdout.py"], [[]], 0),
        ("CW001", "python-guard-release-2", ["python_guard_release_2.py"], [[]], 0),
        ("CW001", "python-guard-boundary-1", ["python_guard_boundary.py"], [[]], 0),
        ("CW002", "settings-source-holdout", ["settings_source_holdout.py"], [[]], 0),
        ("CW002", "settings-platform-release-1", ["settings_source_holdout.py", "--fixture",
                                                    FIX + "settings-platform-release-1.json", "--protocol",
                                                    FIX + "SETTINGS_PLATFORM_RELEASE_1.md"], [[]], 0),
        ("CW004", "compose-cw004-holdout", cw004("compose-cw004-holdout.json", "COMPOSE_HOLDOUT.md"), [wsl], 2),
        ("CW004", "compose-cw004-followup", cw004("compose-cw004-followup.json", "COMPOSE_CW004_FOLLOWUP.md"),
         [wsl], 2),
        ("CW004", "compose-cw004-env-file-content", cw004("compose-cw004-env-file-content.json",
                                                          "COMPOSE_CW004_ENV_FILE_CONTENT.md"), [native, wsl], 0),
        ("CW004", "compose-cw004-release-candidate-1", cw004("compose-cw004-release-candidate-1.json",
                                                             "COMPOSE_CW004_RELEASE_CANDIDATE_1.md"), [native, wsl], 0),
        ("CW005-CW007", "multi-rule-holdout", ["multi_rule_holdout.py"], [wsl], 0),
        ("CW005-CW007", "socket-transport-holdout", ["socket_transport_holdout.py"], [wsl], 0),
        ("CW005-CW007", "contract-release-1", ["contract_release.py"], [native, wsl], 0),
        ("CW005-CW006", "runtime-policy-release-1", ["runtime_policy_holdout.py"], [native], 0),
        ("CW008", "drift-holdout", ["drift_holdout.py"], [wsl], 0),
        ("CW008", "drift-release-1", ["drift_release.py"], [native, wsl], 0),
        ("CW009", "unused-source-holdout", ["unused_source_holdout.py"], [native, wsl], 0),
        ("CW009", "unused-source-release-1", ["unused_source_holdout.py", "--fixture",
                                              FIX + "unused-source-release-1.json", "--protocol",
                                              FIX + "UNUSED_SOURCE_RELEASE_1.md"], [native, wsl], 0),
        ("CW010", "coverage-holdout", ["coverage_holdout.py"], [[]], 0),
        ("E03", "diff-source-release-1", ["diff_source_holdout.py"], [native, wsl], 0),
    ]


def pytest_sets(compose, distro):
    return [
        ("CW003", "precedence-holdout", "scripts/test_compose_oracle.py::test_cw003_frozen_precedence_sources"),
        ("CW003", "precedence-release-1", "scripts/test_precedence_release.py"),
        ("CW010", "junit-coverage", "scripts/test_junit_coverage.py"),
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--compose", type=Path, required=True, help="Pinned native Compose executable")
    parser.add_argument("--wsl-distro", required=True)
    parser.add_argument("--python-path", default=os.environ.get("PYTHONPATH", ""),
                        help="Path entries with pytest and the pinned Python references")
    parser.add_argument("--out-dir", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    compose = args.compose.resolve(strict=True)
    args.out_dir.mkdir(parents=True, exist_ok=False)
    out = args.out_dir.resolve()
    env = {**os.environ, "PYTHONPATH": args.python_path}
    rows = []
    for rule, name, command, references, expected in sets(compose, args.wsl_distro):
        for reference in references:
            label = "native" if "--compose" in reference else "wsl" if reference else "local"
            receipt = out / f"{name}-{label}.json"
            argv = [sys.executable, str(SCRIPTS / command[0]), *command[1:], "--binary", str(binary), *reference, "--out", str(receipt)]
            started = time.monotonic()
            result = subprocess.run(argv, cwd=ROOT, env=env, capture_output=True, timeout=1800)
            rows.append({"rule": rule, "set": name, "reference": label, "exit": result.returncode,
                         "expected_exit": expected, "matched": result.returncode == expected,
                         "seconds": round(time.monotonic() - started, 1),
                         "receipt": receipt.name if receipt.exists() else None,
                         "stderr_tail": result.stderr.decode("utf-8", errors="replace")[-300:]
                         if result.returncode != expected else ""})
            print(json.dumps({key: rows[-1][key] for key in ("rule", "set", "reference", "exit", "matched")}),
                  flush=True)
    for rule, name, target in pytest_sets(compose, args.wsl_distro):
        for label, extra in (("native", {"CW_COMPOSE": str(compose)}), ("wsl", {"CW_COMPOSE_WSL_DISTRO": args.wsl_distro})):
            if name == "junit-coverage" and label == "wsl":
                continue
            receipt = out / f"{name}-{label}.xml"
            run_env = {key: value for key, value in env.items() if key not in ("CW_COMPOSE", "CW_COMPOSE_WSL_DISTRO")}
            run_env.update(extra, CW_TEST_BIN=str(binary))
            result = subprocess.run([sys.executable, "-m", "pytest", "-q", "-p", "no:cacheprovider", target,
                                     f"--junitxml={receipt}"], cwd=ROOT, env=run_env, capture_output=True, timeout=1800)
            rows.append({"rule": rule, "set": name, "reference": label, "exit": result.returncode, "expected_exit": 0,
                         "matched": result.returncode == 0, "receipt": receipt.name,
                         "stdout_tail": result.stdout.decode("utf-8", errors="replace")[-300:]})
            print(json.dumps({key: rows[-1][key] for key in ("rule", "set", "reference", "exit", "matched")}),
                  flush=True)
    summary = {"runs": len(rows), "matched": sum(row["matched"] for row in rows),
               "rules": sorted({row["rule"] for row in rows})}
    receipt = {"schema_version": "configwitness-release-matrix/1",
               "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
               "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
               "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
               "compose_sha256": hashlib.sha256(compose.read_bytes()).hexdigest(), "wsl_distro": args.wsl_distro,
               "platform": platform.platform(), "python": platform.python_version(),
               "summary": summary, "runs": rows}
    (out / "matrix.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary))
    return int(summary["runs"] != summary["matched"])


if __name__ == "__main__":
    raise SystemExit(main())
