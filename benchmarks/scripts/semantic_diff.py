"""E03 comparison using hand-labeled Git revisions of synthetic Compose files."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

from run import ROOT, execute, measure, memory_total


SAMPLE = ".env.example"
COMPOSE = "compose.yaml"
BASE = {
    SAMPLE: "PRIMARY_PORT=8080\nBACKUP_PORT=8180\n",
    COMPOSE: """services:
  api:
    environment:
      PORT: "${PRIMARY_PORT:-${BACKUP_PORT}}"
    ports:
      - "9000:8000"
  worker:
    environment:
      PORT: "7777"
""",
}
FALLBACK = {**BASE, SAMPLE: "PRIMARY_PORT=\nBACKUP_PORT=8180\n"}
PRIMARY = "host_interpolation:workspace:PRIMARY_PORT"
BACKUP = "host_interpolation:workspace:BACKUP_PORT"
SERVICE = "service:api:PORT"
RUNTIME = "container_runtime:api:PORT"
PUBLISHED_BEFORE = "host_interpolation:api:published/*/tcp/9000"
PUBLISHED_AFTER = "host_interpolation:api:published/*/tcp/9001"
CASES = (
    ("comment", BASE, {SAMPLE: "# documentation\n" + BASE[SAMPLE]}, {}, {}),
    ("assignment-order", BASE, {SAMPLE: "BACKUP_PORT=8180\nPRIMARY_PORT=8080\n"}, {}, {}),
    ("active-primary", BASE, {SAMPLE: BASE[SAMPLE].replace("8080", "8081")},
     {key: ["8080", "8081"] for key in (PRIMARY, SERVICE, RUNTIME)}, {PRIMARY: [SERVICE, RUNTIME]}),
    ("inactive-fallback", BASE, {SAMPLE: BASE[SAMPLE].replace("8180", "8181")},
     {BACKUP: ["8180", "8181"]}, {BACKUP: []}),
    ("active-fallback", FALLBACK, {SAMPLE: FALLBACK[SAMPLE].replace("8180", "8181")},
     {key: ["8180", "8181"] for key in (BACKUP, SERVICE, RUNTIME)}, {BACKUP: [SERVICE, RUNTIME]}),
    ("published-port-only", BASE, {COMPOSE: BASE[COMPOSE].replace("9000:8000", "9001:8000")},
     {PUBLISHED_BEFORE: [9000, None], PUBLISHED_AFTER: [None, 9001]}, {}),
)
ARGS = ["diff", "HEAD~1", "HEAD", "--format", "json", "--fail-on", "never"]


def key_id(key):
    return ":".join(key[field] for field in ("scope", "owner", "name"))


def effective_value(value):
    if value is None:
        return None
    return value["value"]["value"] if value["state"] == "known" else {"state": value["state"]}


def read_result(report, roots):
    changed = {}
    impacts = {}
    for row in report["keys"]:
        identity = key_id(row["key"])
        if row["effective"] != "unchanged":
            changed[identity] = [effective_value(row["base_value"]), effective_value(row["head_value"])]
        if identity in roots:
            impacts[identity] = {}
            for revision in ("base", "head"):
                impact = row[f"{revision}_impact"]
                impacts[identity][revision] = {} if impact is None else {
                    key_id(node["key"]): {"from": key_id(node["via"]["from"]), "certain": node["certain"]}
                    for node in impact["nodes"]
                }
    return changed, impacts


def evaluate(binary, case):
    name, base, edits, expected, downstream = case
    wanted_paths = sorted(edits)
    expected_impacts = {
        root: {revision: {
            target: {"from": predecessor, "certain": True}
            for target, predecessor in zip(path, [root, *path])
        } for revision in ("base", "head")}
        for root, path in downstream.items()
    }

    with tempfile.TemporaryDirectory(prefix="cw-semantic-diff-") as directory:
        workspace = Path(directory)
        git_env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                       GIT_AUTHOR_DATE="2026-11-28T00:00:00Z", GIT_COMMITTER_DATE="2026-11-28T00:00:00Z")
        git_args = ["git", "-c", "user.name=ConfigWitness benchmark", "-c", "user.email=fixture@example.invalid",
                    "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]

        def git(*args):
            return subprocess.check_output([*git_args, *args], cwd=workspace, env=git_env, text=True).strip()

        git("init", "--quiet", "--template=")
        for filename, contents in base.items():
            (workspace / filename).write_text(contents, encoding="ascii", newline="\n")
        git("add", ".")
        git("commit", "--quiet", "-m", "base")
        for filename, contents in edits.items():
            (workspace / filename).write_text(contents, encoding="ascii", newline="\n")
        git("commit", "--quiet", "-am", "head")
        revisions = [git("rev-parse", ref) for ref in ("HEAD~1", "HEAD")]
        text_diff_paths = sorted(git("diff", "--name-only", *revisions).splitlines())
        runs = []
        for _ in range(5):
            process, report = execute(binary, ARGS, workspace)
            row = {**process, "ok": False}
            if report is not None:
                changed, impacts = read_result(report, downstream)
                syntax = sorted(item["path"] for item in report["syntax"])
                row.update(changed=changed, impacts=impacts, syntax=syntax,
                           impact_truncated=report["impact_truncated"])
                row["ok"] = (changed == expected and impacts == expected_impacts and syntax == wanted_paths
                             and not report["impact_truncated"]
                             and [report["base_revision"], report["head_revision"]] == revisions)
            runs.append(row)
        clean = not git("status", "--porcelain")

    return {
        "case": name, "revisions": revisions, "expected_changes": expected, "expected_impacts": expected_impacts,
        "expected_syntax": wanted_paths, "text_diff_paths": text_diff_paths,
        "text_diff_change_classification_matches": bool(text_diff_paths) == bool(expected),
        "workspace_clean": clean, "timing": measure(runs), "runs": runs,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    cases = [evaluate(binary, case) for case in CASES]
    passed = all(case["workspace_clean"] and all(run["ok"] for run in case["runs"]) for case in cases)
    summary = {
        "cases": len(cases), "exact_semantic_observations": sum(run["ok"] for case in cases for run in case["runs"]),
        "observations": sum(len(case["runs"]) for case in cases),
        "text_diff_change_classification_matches": sum(case["text_diff_change_classification_matches"] for case in cases),
    }
    receipt = {
        "schema_version": "configwitness-semantic-diff-experiment/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "benchmark_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "git_version": subprocess.check_output(["git", "--version"], text=True).strip(),
        "host": {"platform": platform.platform(), "architecture": platform.machine(),
                 "processor": platform.processor(), "logical_cpus": os.cpu_count(), "memory_bytes": memory_total()},
        "command": ["configwitness", *ARGS], "summary": summary, "passed": passed, "cases": cases,
    }
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps(summary))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
