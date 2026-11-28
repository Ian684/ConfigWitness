"""Run isolated builds with solver pruning and complete-witness validation ablations."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import tempfile

from run import ROOT, execute, measure, memory_total


PRUNING = """        if self.feasible && satisfied == Truth::True {
            return;
        }
"""
VALIDATION = """        if !verify(self.rule, self.domain, self.baseline, &witness) {
            self.interrupted = Some(SearchReason::VerificationFailed);
            return;
        }
"""
BACKFILL = "        assignment.extend_from_slice(&self.extension);"
FAULT = "        assignment.extend(self.extension.iter().skip(1).cloned());"
VARIANTS = {
    "baseline": (),
    "no_satisfied_subtree_pruning": ((PRUNING, ""),),
    "no_backfill_verification": ((VALIDATION, ""),),
    "omitted_projected_key": ((BACKFILL, FAULT),),
    "omitted_projected_key_no_verification": ((BACKFILL, FAULT), (VALIDATION, "")),
}
EXPERIMENTS = {
    "baseline": ("guard", "witness"),
    "no_satisfied_subtree_pruning": ("guard",),
    "no_backfill_verification": ("witness",),
    "omitted_projected_key": ("witness",),
    "omitted_projected_key_no_verification": ("witness",),
}
EXPECTED = {
    ("baseline", "guard"): ("unsat", None, None, False),
    ("baseline", "witness"): ("sat", None, 1, True),
    ("no_satisfied_subtree_pruning", "guard"): ("unsat", None, None, False),
    ("no_backfill_verification", "witness"): ("sat", None, 1, True),
    ("omitted_projected_key", "witness"): ("unknown", "verification_failed", None, False),
    ("omitted_projected_key_no_verification", "witness"): ("sat", None, 1, False),
}


def key(name):
    return {"scope": "project", "owner": "ablation", "name": name}


def value(enabled):
    return {"state": "known", "value": {"type": "boolean", "value": enabled}}


def write_fixture(directory, experiment):
    directory.mkdir()
    enabled = key("A_ENABLED")
    route = key("B_ROUTE")
    auxiliaries = [key(f"X_OPTION_{index:02}") for index in range(12)]
    entries = [enabled, route, *auxiliaries]
    baseline = {entry["name"]: entry == route or (experiment == "witness" and entry == enabled)
                for entry in entries}
    rule = {
        "id": "enabled-route", "code": "CW006", "severity": "warning",
        "when": {"op": "truthy", "value": {"kind": "key", "key": enabled}},
        "requires": {"op": "truthy", "value": {"kind": "key", "key": route}},
    }
    domain = {
        "schema_version": "configwitness-domain/1",
        "variables": [{"key": entry, "weight": 1,
                       "values": [value(True)] if entry == route and experiment == "guard"
                       else [value(False), value(True)]} for entry in entries],
        "baseline": [{"key": entry, "value": value(baseline[entry["name"]])} for entry in entries],
    }
    (directory / "domain.json").write_text(json.dumps(domain), encoding="utf-8")
    (directory / "rules.json").write_text(json.dumps({
        "schema_version": "configwitness-rules/1", "rules": [rule],
    }), encoding="utf-8")
    return baseline


def valid_witness(witness, baseline):
    entries = witness["assignment"]
    values = {entry["key"]["name"]: entry["value"] for entry in entries}
    if len(entries) != len(baseline) or set(values) != set(baseline):
        return False
    if any(encoded not in (value(False), value(True)) for encoded in values.values()):
        return False
    changes = {name: encoded for name, encoded in values.items() if encoded != value(baseline[name])}
    delta = {entry["key"]["name"]: entry["value"] for entry in witness["delta"]}
    return (values["A_ENABLED"] == value(True) and values["B_ROUTE"] == value(False)
            and delta == changes and len(witness["delta"]) == len(changes)
            and witness["cost"] == len(changes))


def evaluate(binary, directory, experiment, variant, repetitions):
    baseline = write_fixture(directory, experiment)
    strategy = "full" if experiment == "guard" else "sliced"
    rows = []
    for repeat in range(repetitions):
        receipt, report = execute(binary, [
            "counterexamples", "--rules", "rules.json", "--domain", "domain.json",
            "--strategy", strategy, "--max-results", "1",
        ], directory)
        query = report["queries"][0] if report else {}
        witnesses = query.get("witnesses", [])
        cost = witnesses[0]["cost"] if witnesses else None
        valid = len(witnesses) == 1 and valid_witness(witnesses[0], baseline)
        observed = (query.get("status"), query.get("reason"), cost, valid)
        rows.append({
            **receipt, "variant": variant, "experiment": experiment, "repeat": repeat,
            "status": query.get("status"), "reason": query.get("reason"), "cost": cost,
            "nodes": query.get("visited_nodes"), "sliced_variables": query.get("sliced_variables"),
            "complete": query.get("complete"), "valid_witness": valid,
            "ok": observed == EXPECTED[variant, experiment] and not receipt["timeout"]
                  and query.get("complete") is (variant != "omitted_projected_key"),
        })
    return rows


def extract_source(directory, revision):
    archive = directory / "source.tar"
    with archive.open("wb") as output:
        subprocess.run(["git", "archive", "--format=tar", revision], cwd=ROOT, stdout=output, check=True)
    source = directory / "source"
    source.mkdir()
    with tarfile.open(archive) as bundle:
        bundle.extractall(source, filter="data")
    return source


def mutation(original, changes):
    modified = original
    for before, after in changes:
        if modified.count(before) != 1:
            raise ValueError("Ablation site changed. Review the benchmark against this solver revision.")
        modified = modified.replace(before, after, 1)
    return modified


def build(source, target, cargo):
    env = {name: os.environ[name] for name in (
        "PATH", "SystemRoot", "WINDIR", "TEMP", "TMP", "HOME", "USERPROFILE",
        "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "CARGO_HOME", "ProgramFiles", "ProgramFiles(x86)",
        "ProgramData", "LOCALAPPDATA", "LIB", "LIBPATH", "INCLUDE", "VCINSTALLDIR",
        "VCToolsInstallDir", "WindowsSdkDir", "WindowsSDKVersion", "UniversalCRTSdkDir",
    ) if name in os.environ}
    env["CARGO_TARGET_DIR"] = str(target)
    env["CARGO_NET_OFFLINE"] = "true"
    return subprocess.run([cargo, "build", "--release", "--locked", "--offline", "-p", "configwitness"],
                          cwd=source, env=env, capture_output=True, timeout=300)


def collect(directory, revision, cargo, repetitions):
    source = extract_source(directory, revision)
    solver = source / "crates/core/src/solver.rs"
    original = solver.read_text(encoding="utf-8")
    target = directory / "target"
    exe = "configwitness.exe" if os.name == "nt" else "configwitness"
    binary = target / "release" / exe
    builds = {}
    rows = []
    for variant, changes in VARIANTS.items():
        text = mutation(original, changes)
        solver.write_bytes(text.encode("utf-8"))
        result = build(source, target, cargo)
        builds[variant] = {"exit_code": result.returncode,
                           "solver_sha256": hashlib.sha256(text.encode("utf-8")).hexdigest()}
        if result.returncode != 0:
            # Read build output in the terminal while retaining the failed status in the receipt.
            print(result.stderr.decode("utf-8", errors="replace"))
            break
        builds[variant]["binary_sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
        for experiment in EXPERIMENTS[variant]:
            rows.extend(evaluate(binary, directory / f"{variant}-{experiment}", experiment, variant, repetitions))
    return builds, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--repetitions", type=int, choices=range(5, 31), default=5)
    args = parser.parse_args()
    cargo = shutil.which("cargo")
    if not cargo:
        parser.error("cargo is required on PATH")
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    with tempfile.TemporaryDirectory(prefix="cw-solver-ablation-") as scratch:
        builds, rows = collect(Path(scratch), revision, cargo, args.repetitions)
    groups = {}
    for row in rows:
        groups.setdefault(f"{row['variant']}/{row['experiment']}", []).append(row)
    summaries = {}
    for name, group in groups.items():
        summaries[name] = {**measure(group), "nodes": sorted({row["nodes"] for row in group if row["nodes"] is not None}),
                           "valid_witnesses": sum(row["valid_witness"] for row in group)}
    baseline_nodes = summaries.get("baseline/guard", {}).get("nodes") or []
    unpruned_nodes = summaries.get("no_satisfied_subtree_pruning/guard", {}).get("nodes") or []
    pruning_reduced_nodes = (len(baseline_nodes) == len(unpruned_nodes) == 1
                             and baseline_nodes[0] < unpruned_nodes[0])
    good = (len(rows) == len(EXPECTED) * args.repetitions and all(row["ok"] for row in rows)
            and pruning_reduced_nodes
            and len({build["binary_sha256"] for build in builds.values() if build["exit_code"] == 0}) == len(VARIANTS))
    receipt = {
        "schema_version": "configwitness-solver-ablation/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "source_commit": revision, "repetitions": args.repetitions,
        "platform": {"os": platform.system(), "release": platform.release(), "architecture": platform.machine(),
                     "processor": platform.processor(), "logical_cpus": os.cpu_count(),
                     "physical_memory_bytes": memory_total()},
        "cargo": subprocess.check_output([cargo, "--version"], text=True).strip(),
        "builds": builds, "summary": summaries, "raw": rows,
        "pruning_reduced_nodes": pruning_reduced_nodes, "evaluation_passed": good,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"evaluation_passed": good, "summary": summaries}, indent=2))
    return int(not good)


if __name__ == "__main__":
    raise SystemExit(main())
