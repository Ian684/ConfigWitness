"""Measure full scans at fixed graph sizes and two dependency densities."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

from run import MEMORY_METHOD, ROOT, TIME_LIMIT_SECONDS, execute, measure, memory_total


SIZES = (100, 1_000, 10_000)
DENSITIES = (1, 6)
TIME_GOALS = {1_000: 2, 10_000: 15}
MEMORY_GOAL = 512 * 1024**2


def fixture(directory, keys, references):
    derived_count = keys // 3
    host_count = keys - 2 * derived_count
    host_names = [f"H{index:04}" for index in range(host_count)]
    inputs = dict(zip(host_names, map(str, range(host_count))))
    sample = "".join(f"{name}={value}\n" for name, value in inputs.items())
    expected = {("host_interpolation", "workspace", name): value for name, value in inputs.items()}
    edges = set()
    bindings = {}
    for index in range(derived_count):
        name = f"V{index:04}"
        source_names = [host_names[(index + offset) % host_count] for offset in range(references)]
        bindings[name] = "".join("$" + "{" + source + "}" for source in source_names)
        setting = ("service", "api", name)
        runtime = ("container_runtime", "api", name)
        expected[setting] = expected[runtime] = "".join(inputs[source] for source in source_names)
        edges.add((setting, runtime, "flows_to"))
        for source in source_names:
            edges.add((("host_interpolation", "workspace", source), setting, "references"))
    model = {"services": {"api": {"image": "synthetic:test", "environment": bindings}}}
    compose = json.dumps(model, separators=(",", ":"))
    (directory / ".env.example").write_bytes(sample.encode("ascii"))
    (directory / "compose.yaml").write_bytes(compose.encode("ascii"))
    return expected, edges, hashlib.sha256((sample + "\0" + compose).encode("ascii")).hexdigest()


def scoped(key):
    return key["scope"], key["owner"], key["name"]


def evaluate_report(report, expected, edges):
    if report is None:
        return False, None, None
    values = report["values"]
    dependencies = report["dependencies"]
    known = {
        scoped(item["key"]): item["value"]["value"]["value"]
        for item in values
        if item["value"]["state"] == "known" and item["value"]["value"]["type"] == "string"
    }
    actual_edges = {(scoped(edge["from"]), scoped(edge["to"]), edge["kind"]) for edge in dependencies}
    exact = (len(values) == len(expected) and known == expected
             and len(dependencies) == len(edges) and actual_edges == edges and not report["issues"])
    return exact, len(values), len(dependencies)


def collect(binary, repetitions, directory):
    rows = []
    fixtures = []
    for size in SIZES:
        for density in DENSITIES:
            expected, edges, digest = fixture(directory, size, density)
            case = f"{size}-keys-{density}-refs"
            fixtures.append({"id": case, "keys": size, "references_per_binding": density,
                             "edges": len(edges), "fixture_sha256": digest})
            for repeat in range(repetitions):
                receipt, report = execute(binary, ["scan", ".", "--format", "json", "--fail-on", "never"], directory)
                exact, keys, dependencies = evaluate_report(report, expected, edges)
                analysis_id = None if report is None else report.get("analysis_id")
                rows.append({
                    **receipt, "case": case, "repeat": repeat, "actual_keys": keys,
                    "actual_edges": dependencies, "analysis_id": analysis_id, "ok": exact and bool(analysis_id),
                })
    return fixtures, rows


def summarize(fixtures, rows):
    summaries = {}
    for fixture in fixtures:
        case = fixture["id"]
        series = [row for row in rows if row["case"] == case]
        summary = measure(series)
        p95 = summary["p95_nearest_rank_s"]
        peak = summary["peak_rss_bytes"]
        goal = TIME_GOALS.get(fixture["keys"])
        summary.update(
            deterministic=len({row["analysis_id"] for row in series}) == 1 and not summary["failed"],
            time_goal_s=goal, time_goal_met=None if goal is None else p95 is not None and p95 <= goal,
            memory_goal_bytes=MEMORY_GOAL, memory_goal_met=None if peak is None else peak <= MEMORY_GOAL,
        )
        summaries[case] = summary
    return summaries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--binary-source-commit", help="Source revision of a separately packaged binary")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--repetitions", type=int, choices=range(5, 31), default=5)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    binary_revision = revision
    if args.binary_source_commit:
        binary_revision = subprocess.check_output(
            ["git", "rev-parse", "--verify", "--end-of-options", f"{args.binary_source_commit}^{{commit}}"],
            cwd=ROOT, text=True,
        ).strip()
    version = subprocess.check_output([binary, "--version"], text=True).strip()
    with tempfile.TemporaryDirectory(prefix="cw-density-") as scratch:
        fixtures, rows = collect(binary, args.repetitions, Path(scratch))
    summaries = summarize(fixtures, rows)
    receipt = {
        "schema_version": "configwitness-density-benchmark/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": {"os": platform.system(), "release": platform.release(), "architecture": platform.machine(),
                     "processor": platform.processor(), "logical_cpus": os.cpu_count(),
                     "physical_memory_bytes": memory_total()},
        "source_commit": revision, "binary_source_commit": binary_revision,
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "tool_version": version, "python": platform.python_version(),
        "scenarios": fixtures, "repetitions": args.repetitions,
        "timeout_seconds": TIME_LIMIT_SECONDS, "scan_command": "configwitness scan . --format json --fail-on never",
        "memory_method": MEMORY_METHOD,
        "summary": summaries, "raw": rows,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps(summaries, indent=2))
    return int(any(not row["ok"] for row in rows) or any(
        not group["deterministic"] or group["time_goal_met"] is False or group["memory_goal_met"] is False
        for group in summaries.values()
    ))


if __name__ == "__main__":
    raise SystemExit(main())
