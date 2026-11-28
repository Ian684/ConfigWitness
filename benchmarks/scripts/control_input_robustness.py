"""E09 check bounded failure and redaction for synthetic CLI inputs."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import subprocess
import tempfile

from run import ROOT


SEED = 413802
CANARY = b"only-for-robustness-oracle"
CONTROL = ROOT / "fixtures/workspace/scenario-testing.json"


def inputs():
    valid = json.loads(CONTROL.read_bytes())
    encoded = json.dumps(valid).encode("ascii")
    yield "unsupported-version", json.dumps({**valid, "schema_version": "configwitness-scenario/999"}).encode()
    yield "unknown-property", json.dumps({**valid, "fixture_unknown": True}).encode()
    yield "incorrect-field-type", json.dumps({**valid, "compose_files": 42}).encode()
    yield "invalid-utf8", encoded[:-1] + b"\xff}"
    yield "over-limit-valid-json", encoded + b" " * (128 * 1024 - len(encoded) + 1)
    for index, end in enumerate(random.Random(SEED).sample(range(1, len(encoded)), 32)):
        yield f"truncated-json-{index:02}", encoded[:end]


def run(binary, workspace, args):
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR") if key in os.environ}
    try:
        result = subprocess.run([binary, *args], cwd=workspace, env=env, capture_output=True, timeout=8)
    except subprocess.TimeoutExpired:
        return {"timeout": True, "exit_code": None, "redacted": None, "stdout_bytes": None}, None
    output = result.stdout + result.stderr
    return {"timeout": False, "exit_code": result.returncode, "redacted": CANARY not in output,
            "stdout_bytes": len(result.stdout), "stderr_bytes": len(result.stderr)}, result.stdout


def evaluate(binary, workspace):
    sample = workspace / ".env.example"
    sample.write_bytes(b"API_TOKEN=" + CANARY + b"\n")
    control = workspace / "control.json"
    base_args = ("scan", ".", "--format", "json", "--fail-on", "never")
    rows = []
    for name, content in inputs():
        control.write_bytes(content)
        facts, _ = run(binary, workspace, (*base_args, "--scenario", control.name))
        rows.append({"case": name, "input_bytes": len(content), "expected_exit": 2, **facts,
                     "passed": facts["exit_code"] == 2 and facts["redacted"] and facts["stdout_bytes"] == 0})
    control.unlink()

    facts, stdout = run(binary, workspace, base_args)
    report = json.loads(stdout) if facts["exit_code"] == 0 else {}
    masked = any(row["key"]["name"] == "API_TOKEN" and row["value"]["state"] == "redacted"
                 for row in report.get("values", []))
    rows.append({"case": "secret-redaction-control", "expected_exit": 0, **facts, "observed_redacted_value": masked,
                 "passed": facts["exit_code"] == 0 and facts["redacted"] and masked})

    (workspace / "compose.yaml").write_text("services: []\n", encoding="ascii")
    facts, stdout = run(binary, workspace, (*base_args, "--strict"))
    report = json.loads(stdout) if facts["exit_code"] == 3 else {}
    issues = [issue["kind"] for issue in report.get("issues", []) if issue["path"] == "compose.yaml"]
    rows.append({"case": "unsupported-structure-strict", "expected_exit": 3, **facts, "compose_issues": issues,
                 "passed": facts["exit_code"] == 3 and facts["redacted"] and bool(issues)})
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="cw-control-robustness-") as directory:
        rows = evaluate(binary, Path(directory))
    passed = sum(row["passed"] for row in rows)
    receipt = {
        "schema_version": "configwitness-control-input-robustness/1", "platform": platform.platform(),
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"), "seed": SEED,
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "fixture_sha256": hashlib.sha256(CONTROL.read_bytes()).hexdigest(),
        "cases": len(rows), "passed": passed, "results": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "cases": len(rows),
                      "failed": [row["case"] for row in rows if not row["passed"]]}))
    return int(passed != len(rows))


if __name__ == "__main__":
    raise SystemExit(main())
