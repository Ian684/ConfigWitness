"""Compare witness cost and guarded single-edit repair with a real synthetic application."""

import argparse
from datetime import datetime, timezone
from functools import partial
import hashlib
from itertools import product
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

from compose_holdout import ROOT, native_reference
from repair_baseline import equals, sample_bytes
from runtime_policy_app import outcomes
from run import memory_total


FIXTURE = "benchmarks/fixtures/runtime-policy-release-1.json"
PROTOCOL = "benchmarks/fixtures/RUNTIME_POLICY_RELEASE_1.md"
APP = "benchmarks/scripts/runtime_policy_app.py"
EVALUATOR = "benchmarks/scripts/runtime_policy_holdout.py"
SCENARIO = "runtime-policy"
TARGET = "application-contract"
PROTECTED = "protected-deployment"
INPUT = ["--scenario", "scenario.json", "--rules", "rules.json"]
WITNESS = ["counterexamples", *INPUT, "--root", ".", "--domain", "witness.json", "--rule", TARGET]
REPAIR = ["repair", *INPUT, "--domain", "repair.json", "--finding", TARGET, "--allow", ".env.example"]


def all_of(*terms):
    return {"op": "and", "terms": list(terms)}


def rules(case):
    policy = {"id": TARGET, "code": case["rule"], "severity": "error"}
    if case["id"] == "offline-routing":
        policy.update(when=equals("MODE", "offline"), requires=equals("SINK", "local"))
        protected = all_of(equals("MODE", "offline"), equals("AUDIT", "on"))
    elif case["id"] == "schema-handshake":
        left = equals("PRODUCER", "json")["left"]
        right = equals("CONSUMER", "json")["left"]
        policy["requires"] = {"op": "compare", "operation": "equal", "left": left, "right": right}
        protected = equals("CONSUMER", "json")
    elif case["id"] == "maintenance-drain":
        policy.update(when=equals("MODE", "maintenance"),
                      requires=all_of(equals("QUEUE", "drain"), equals("RETRIES", "0")))
        protected = equals("MODE", "maintenance")
    else:
        raise ValueError(f"Unregistered policy {case['id']!r}")
    return {"schema_version": "configwitness-rules/1", "rules": [
        policy, {"id": PROTECTED, "code": "CW006", "severity": "error", "requires": protected},
    ]}


def domain(case, scope, owner):
    return {"schema_version": "configwitness-domain/1", "variables": [
        {"key": {"scope": scope, "owner": owner, "name": name}, "weight": case["weights"][name],
         "values": [{"state": "known", "value": {"type": "string", "value": value}} for value in values]}
        for name, values in case["variables"].items()
    ]}


def prepare(folder, case):
    settings = {key: "${" + key + "}" for key in case["variables"]}
    files = {
        "compose.json": {"services": {"api": {"image": "fixture:synthetic", "environment": settings}}},
        "scenario.json": {"schema_version": "configwitness-scenario/1", "id": SCENARIO, "platform": "linux",
                          "compose_files": ["compose.json"], "env_files": [], "profiles": [],
                          "versions": {"compose": "2.40.3"}, "assumptions": [], "secret_policy": "symbolic",
                          "limits": {"files": 20, "bytes_per_file": 65536, "depth": 4}},
        "rules.json": rules(case),
        "witness.json": domain(case, "service", "api"),
        "repair.json": domain(case, "host_interpolation", SCENARIO),
    }
    for name, data in files.items():
        (folder / name).write_text(json.dumps(data), encoding="ascii")


def clean_env():
    return {key: os.environ[key] for key in ("PATH", "Path", "SYSTEMROOT", "WINDIR") if key in os.environ}


def run(folder, args, data=None):
    result = subprocess.run(args, input=data, capture_output=True, env=clean_env(), cwd=folder, timeout=30)
    return {"exit": result.returncode, "report": json.loads(result.stdout) if result.returncode == 0 else None,
            "error": result.stderr.decode("utf-8", errors="replace").strip() if result.returncode else None}


def observe(oracle, folder, policy, values):
    rendered = oracle(folder, ["-p", "cw-runtime-policy", "config", "--format", "json"], values)
    if rendered.returncode != 0:
        return {"compose_exit": rendered.returncode, "application": None}
    environment = json.loads(rendered.stdout)["services"]["api"]["environment"]
    application = run(folder, [sys.executable, "-I", "-S", ROOT / APP, policy], json.dumps(environment).encode("ascii"))
    return {"compose_exit": 0, "environment": environment, "application": application}


def observed_result(observation):
    return (observation.get("application") or {}).get("report")


def weighted_edit(before, after, weights):
    return sum(weights[key] for key in before if before[key] != after[key])


def expected_results(case):
    policy = case["id"]
    working, broken = case["working"], case["broken"]
    weights = case["weights"]
    assignments = [dict(zip(case["variables"], values)) for values in product(*case["variables"].values())]
    violations = [values for values in assignments if not outcomes(policy, values)[0]]
    single_edits = [values for values in assignments if sum(broken[key] != values[key] for key in broken) == 1]
    repairs = [values for values in single_edits if all(outcomes(policy, values))]
    return {"enumerated": len(assignments), "first_violation": violations[0],
            "first_cost": weighted_edit(working, violations[0], weights),
            "min_witness_cost": min(weighted_edit(working, values, weights) for values in violations),
            "single_edits": len(single_edits), "safe_single_edits": len(repairs),
            "min_repair_cost": min((weighted_edit(broken, values, weights) for values in repairs), default=None)}


def evaluate(case, binary, oracle, folder):
    policy = case["id"]
    working, broken = case["working"], case["broken"]
    expected = expected_results(case)
    prepare(folder, case)
    sample = folder / ".env.example"
    sample.write_bytes(sample_bytes(working))
    snapshots = {"working": observe(oracle, folder, policy, working),
                 "broken": observe(oracle, folder, policy, broken),
                 "first_edit": observe(oracle, folder, policy, {**broken, **case["first_edit"]})}
    witness = run(folder, [binary, *WITNESS])
    queries = (witness["report"] or {}).get("queries", [])
    query = queries[0] if len(queries) == 1 else {}
    chosen = next(iter(query.get("witnesses", [])), None)
    assignment = {entry["key"]["name"]: entry["value"]["value"]["value"]
                  for entry in chosen["assignment"]} if chosen else None
    replay = observe(oracle, folder, policy, assignment) if assignment is not None else None
    sample.write_bytes(sample_bytes(broken))
    preview = run(folder, [binary, *REPAIR])
    report = preview["report"] or {}
    proposals = report.get("candidates", [])
    preserved = sample.read_bytes() == sample_bytes(broken)
    patch_exit = None
    repaired = None
    if proposals and preserved and proposals[0]["path"] == ".env.example":
        patch = proposals[0]["patch"].encode("ascii")
        applied = subprocess.run(["git", "apply", "--include=.env.example", "--unidiff-zero", "-"],
                                 input=patch, capture_output=True, cwd=folder, env=clean_env(), timeout=10)
        patch_exit = applied.returncode
        if patch_exit == 0:
            actual = dict(line.split("=", 1) for line in sample.read_text(encoding="ascii").splitlines())
            repaired = observe(oracle, folder, policy, actual)
    checks = {
        "reference_inputs": [observed_result(snapshots[name]) for name in snapshots]
                            == [[True, True], [False, True], [True, False]],
        "witness": chosen is not None and query.get("status") == "sat" and query.get("optimal") is True
                   and set(assignment) == set(working) and (observed_result(replay) or [])[:1] == [False]
                   and weighted_edit(working, assignment, case["weights"]) == chosen["cost"]
                   == expected["min_witness_cost"] == case["witness_cost"],
        "repair": preserved and not report.get("incomplete", True) and report.get("status") == case["repair_status"]
                  and expected["min_repair_cost"] == case["repair_cost"]
                  and ((bool(proposals) and proposals[0]["cost"] == {"files": 1, "keys": 1, "weight": case["repair_cost"]}
                        and patch_exit == 0 and observed_result(repaired) == [True, True]) if case["repair_cost"] is not None
                       else (not proposals and report.get("considered") == expected["single_edits"])),
    }
    return {"case": policy, "enumeration": expected, "observations": snapshots, "witness": witness, "replay": replay,
            "preview": preview, "preview_preserved_bytes": preserved, "patch_exit": patch_exit,
            "repaired": repaired, "checks": checks, "passed": all(checks.values())}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--compose", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    paths = [FIXTURE, PROTOCOL, APP]
    freeze = subprocess.check_output(["git", "log", "--diff-filter=A", "--format=%H", "--", FIXTURE],
                                     cwd=ROOT, text=True, timeout=15).strip()
    if (not freeze or subprocess.run(["git", "diff", "--quiet", freeze, "--", *paths], cwd=ROOT, timeout=15).returncode
            or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", EVALUATOR], cwd=ROOT, timeout=15).returncode):
        parser.error("Use the frozen protocol, manifest and application with a committed evaluator.")
    data = (ROOT / FIXTURE).read_bytes()
    fixture = json.loads(data)
    binary = args.binary.resolve(strict=True)
    oracle = partial(native_reference, args.compose.resolve(strict=True))
    if platform.python_version() != fixture["python_version"]:
        parser.error("Use the frozen CPython build.")
    results = []
    with tempfile.TemporaryDirectory(prefix="cw-policy-runtime-") as directory:
        folder = Path(directory)
        response = oracle(folder, ["version", "--short"], {})
        build = response.stdout.decode("ascii").strip().removeprefix("v")
        if response.returncode or build != fixture["compose_version"]:
            parser.error("Use the frozen Compose build.")
        for case in fixture["cases"]:
            target = folder / case["id"]
            target.mkdir()
            try:
                results.append(evaluate(case, binary, oracle, target))
            except (subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
                results.append({"case": case["id"], "passed": False, "error": str(error)})
    summary = {"cases": len(results), "passed": sum(result["passed"] for result in results)}
    evaluator = subprocess.check_output(["git", "log", "-1", "--format=%H", "--", EVALUATOR],
                                        cwd=ROOT, text=True, timeout=15).strip()
    receipt = {"schema_version": "configwitness-runtime-policy-holdout/1", "fixture_commit": freeze, "evaluator_commit": evaluator,
               "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
               "fixture_sha256": hashlib.sha256(data).hexdigest(), "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
               "compose": build, "python": platform.python_version(), "commands": {"witness": WITNESS, "repair": REPAIR},
               "host": {"os": platform.platform(), "processor": platform.processor(), "memory_bytes": memory_total()},
               "summary": summary, "results": results}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps(summary))
    return int(summary["cases"] != summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
