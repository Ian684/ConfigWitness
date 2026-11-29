"""Evaluate frozen Git edits with independent native or WSL Compose rendering."""

import argparse
from datetime import datetime, timezone
from functools import partial
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

from compose_holdout import ROOT, native_reference, reference
from run import execute, measure, memory_total
from semantic_diff import effective_value, key_id


FIXTURE = "benchmarks/fixtures/diff-source-release-1.json"
PROTOCOL = "benchmarks/fixtures/DIFF_SOURCE_RELEASE_1.md"
ARGS = ["diff", "HEAD~1", "HEAD", "--scenario", "scenario.json", "--format", "json", "--fail-on", "never"]
SERVICE = "service:api:PORT"
RUNTIME = "container_runtime:api:PORT"


def git(directory, *args):
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               GIT_AUTHOR_DATE="2026-11-29T00:00:00Z", GIT_COMMITTER_DATE="2026-11-29T00:00:00Z")
    return subprocess.check_output([
        "git", "-c", "user.name=ConfigWitness benchmark", "-c", "user.email=fixture@example.invalid",
        "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", *args,
    ], cwd=directory, env=env, text=True, timeout=15).strip()


def snapshot(folder, case, side):
    compose = {"services": {"api": {"image": "synthetic:fixture", **case[side]},
                            "sibling": {"image": "synthetic:fixture", "environment": {"PORT": "7777"}}}}
    (folder / "compose.json").write_bytes(json.dumps(compose, indent=2).encode("ascii"))
    for name, content in {**case.get("files", {}), **case.get(f"{side}_files", {})}.items():
        assert Path(name).name == name and name.endswith(".env")
        (folder / name).write_bytes(content.encode("ascii"))
    host = case.get("host", {})
    if host:
        (folder / ".env.example").write_bytes("".join(f"{key}={value}\n" for key, value in host.items()).encode("ascii"))
    env_files = sorted({*case.get("files", {}), *case.get("base_files", {}), *case.get("head_files", {})})
    if host:
        env_files.insert(0, ".env.example")
    scenario = {"schema_version": "configwitness-scenario/1", "id": "diff-source", "platform": "linux",
                "compose_files": ["compose.json"], "env_files": env_files, "profiles": [],
                "versions": {"compose": "2.40.3"}, "assumptions": [], "secret_policy": "symbolic",
                "limits": {"files": 20, "bytes_per_file": 65536, "depth": 4}}
    (folder / "scenario.json").write_bytes(json.dumps(scenario).encode("ascii"))
    git(folder, "add", "--all")
    git(folder, "commit", "--quiet", "-m", side)


def observe(oracle, folder, host):
    result = oracle(folder, ["-p", "cw-diff-source", "config", "--format", "json"], host)
    if result.returncode:
        return {"exit": result.returncode, "ports": None}
    services = json.loads(result.stdout)["services"]
    return {"exit": 0, "ports": [services[name]["environment"]["PORT"] for name in ("api", "sibling")]}


def inspect_diff(report, case, revisions):
    keys = {key_id(row["key"]): row for row in report["keys"]}
    changed = {identity for identity, row in keys.items() if row["effective"] != "unchanged"}
    service_changes = {identity for identity in changed if identity.startswith(("service:", "container_runtime:"))}
    expected_effective = case["expected"][0] != case["expected"][1]
    expected_change = {SERVICE, RUNTIME} if expected_effective else set()
    values = {identity: [effective_value(row[f"{side}_value"]) for side in ("base", "head")]
              for identity, row in keys.items() if identity in (SERVICE, RUNTIME)}
    syntax = sorted(row["path"] for row in report["syntax"])
    selected_sources = []
    dependency_change = []
    if SERVICE in keys:
        selected_sources = [sorted({candidate["definition"]["source"]["path"]
                                    for candidate in keys[SERVICE][f"{side}_definitions"]
                                    if candidate["status"] == "selected"}) for side in ("base", "head")]
    if "edge_change" in case:
        dependency_change = [sorted({edge["from"]["name"] for edge in report[field]
                                     if key_id(edge["to"]) == SERVICE and edge["from"]["scope"] == "host_interpolation"})
                             for field in ("links_removed", "links_added")]
    ok = (service_changes == expected_change and all(pair == case["expected"] for pair in values.values())
          and (not expected_effective or set(values) == {SERVICE, RUNTIME})
          and syntax == case.get("syntax", ["compose.json"])
          and ("edge_change" not in case or (dependency_change == [[i] for i in case["edge_change"]]
                                             and keys.get(SERVICE, {}).get("links_changed") is True))
          and ("source_change" not in case or (selected_sources == [[i] for i in case["source_change"]]
                                               and keys.get(SERVICE, {}).get("provenance_changed") is True))
          and not report["impact_truncated"] and [report["base_revision"], report["head_revision"]] == revisions)
    return {"ok": ok, "effective_changes": sorted(changed), "values": values, "syntax_paths": syntax,
            "selected_sources": selected_sources, "dependency_change": dependency_change}


def evaluate(binary, oracle, case):
    with tempfile.TemporaryDirectory(prefix="cw-diff-source-") as directory:
        folder = Path(directory)
        git(folder, "init", "--quiet", "--template=")
        reference_results = []
        for side in ("base", "head"):
            snapshot(folder, case, side)
            reference_results.append(observe(oracle, folder, case.get("host", {})))
        revisions = git(folder, "rev-list", "--reverse", "HEAD").splitlines()
        runs = []
        for _ in range(5):
            process, report = execute(binary, ARGS, folder)
            runs.append({**process, **(inspect_diff(report, case, revisions) if report is not None else {"ok": False})})
        clean = not git(folder, "status", "--porcelain")
    oracle_matches = reference_results == [{"exit": 0, "ports": [value, "7777"]} for value in case["expected"]]
    return {"case": case["id"], "revisions": revisions, "reference": reference_results,
            "reference_matches_frozen_labels": oracle_matches, "workspace_clean": clean,
            "timing": measure(runs), "runs": runs, "passed": clean and oracle_matches and all(row["ok"] for row in runs)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    reference_argument = parser.add_mutually_exclusive_group(required=True)
    reference_argument.add_argument("--compose", type=Path)
    reference_argument.add_argument("--wsl-distro")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    freeze = git(ROOT, "log", "--diff-filter=A", "--format=%H", "--", FIXTURE)
    script = Path(__file__).resolve().relative_to(ROOT).as_posix()
    if (not freeze or subprocess.run(["git", "diff", "--quiet", freeze, "--", FIXTURE, PROTOCOL], cwd=ROOT).returncode
            or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", script], cwd=ROOT).returncode):
        parser.error("Run the frozen fixture and protocol with a committed evaluator.")
    raw = (ROOT / FIXTURE).read_bytes()
    fixture = json.loads(raw)
    oracle = partial(native_reference, args.compose.resolve(strict=True)) if args.compose else partial(reference, args.wsl_distro)
    with tempfile.TemporaryDirectory(prefix="cw-diff-compose-version-") as directory:
        check = oracle(Path(directory), ["version", "--short"], {})
    version = check.stdout.decode("ascii").strip().removeprefix("v")
    if check.returncode or version not in fixture["compose_versions"]:
        parser.error(f"Unexpected reference build {version!r}")
    cases = [evaluate(binary, oracle, case) for case in fixture["cases"]]
    summary = {"passed_cases": sum(row["passed"] for row in cases), "cases": len(cases),
               "matching_observations": sum(run["ok"] for case in cases for run in case["runs"])}
    result = {"schema_version": "configwitness-diff-source-holdout/1", "fixture_commit": freeze,
              "evaluator_commit": git(ROOT, "log", "-1", "--format=%H", "--", script),
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "fixture_sha256": hashlib.sha256(raw).hexdigest(), "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "compose": version, "command": ARGS, "git": git(ROOT, "--version"),
              "host": {"os": platform.platform(), "processor": platform.processor(), "memory_bytes": memory_total()},
              "summary": summary, "cases": cases}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary))
    return int(summary["passed_cases"] != summary["cases"])


if __name__ == "__main__":
    raise SystemExit(main())
