"""Score CW005-CW007 contracts whose values arrive through several Compose routes."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile

from holdout import ROOT, metrics
from multi_rule_holdout import CODES, REQUIRED, rules, violates


FIXTURE = "benchmarks/fixtures/contract-release-1.json"
PROTOCOL = "benchmarks/fixtures/CONTRACT_RELEASE_1.md"
SCRIPT = "benchmarks/scripts/contract_release.py"
SHARED = "benchmarks/scripts/multi_rule_holdout.py"
COMPOSE_NAMES = ("compose.json", "compose-override.json")
PAIRS = re.compile(rb'"?([A-Z_]+)"?\s*[:=]\s*"?([^"\n,\]}]*)')


def reference(compose, distro, folder, files, host):
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR") if key in os.environ}
    if compose:
        argv = [str(compose), "--project-directory", str(folder)]
        for name in files:
            argv += ["-f", str(folder / name)]
        process_env = {**env, **host, "DOCKER_CONFIG": str(folder / "docker-config"), "COMPOSE_DISABLE_ENV_FILE": "1"}
        return subprocess.run([*argv, "-p", "cw-contract", "config", "--format", "json"], cwd=folder,
                              env=process_env, capture_output=True, timeout=30)
    wsl = shutil.which("wsl")
    project = subprocess.check_output([wsl, "-d", distro, "--cd", "/", "--exec", "wslpath", "-a", folder.as_posix()],
                                      env=env, encoding="utf-8", timeout=15).strip()
    argv = [wsl, "-d", distro, "--cd", "/", "--exec", "/usr/bin/env", "-i", "PATH=/usr/bin:/bin",
            f"DOCKER_CONFIG={project}/docker-config", "COMPOSE_DISABLE_ENV_FILE=1",
            *(f"{key}={value}" for key, value in sorted(host.items())),
            "/usr/bin/docker", "compose", "--project-directory", project]
    for name in files:
        argv += ["-f", f"{project}/{name}"]
    return subprocess.run([*argv, "-p", "cw-contract", "config", "--format", "json"], env=env,
                          capture_output=True, timeout=30)


def version(compose, distro, folder):
    if compose:
        result = subprocess.run([str(compose), "version", "--short"], capture_output=True, timeout=15, cwd=folder)
    else:
        result = subprocess.run([shutil.which("wsl"), "-d", distro, "--exec", "/usr/bin/docker", "compose",
                                 "version", "--short"], capture_output=True, timeout=15)
    return result.stdout.decode("utf-8", errors="replace").strip().removeprefix("v")


def write_case(folder, case):
    files = COMPOSE_NAMES[:len(case["compose"])]
    raw = {}
    for name, text in zip(files, case["compose"]):
        raw[name] = text.encode("ascii")
    for name, text in case["env_files"].items():
        raw[name] = text.encode("ascii")
    for name, data in raw.items():
        (folder / name).write_bytes(data)
    (folder / "rules.json").write_text(json.dumps(rules(case["family"])), encoding="ascii")
    scenario = {"schema_version": "configwitness-scenario/1", "id": "contract-release", "platform": "linux",
                "compose_files": list(files), "env_files": list(case["env_files"]), "profiles": [],
                "versions": {"compose": "2.40.3"}, "assumptions": [], "secret_policy": "symbolic",
                "limits": {"files": 20, "bytes_per_file": 131072, "depth": 4}}
    if case["host"]:
        bindings = [{"key": {"scope": "host_interpolation", "owner": "contract-release", "name": name},
                     "value": {"state": "missing"} if value is None else
                     {"state": "known", "value": {"type": "string", "value": value}}}
                    for name, value in case["host"].items()]
        (folder / "metadata.json").write_text(json.dumps(
            {"schema_version": "configwitness-environment/1", "bindings": bindings}), encoding="ascii")
        scenario["environment_ref"] = "metadata.json"
    (folder / "scenario.json").write_text(json.dumps(scenario), encoding="ascii")
    return files, raw


def evaluate(binary, compose, distro, case, folder):
    family = case["family"]
    files, raw = write_case(folder, case)
    flat = {}
    for data in raw.values():
        for name, value in PAIRS.findall(data):
            if name.decode("ascii") in REQUIRED[family]:
                flat[name.decode("ascii")] = value.decode("ascii")
    row = {"case": case["id"], "family": family, "mechanism": case["mechanism"], "rule": CODES[family],
           "supported": case["supported"], "frozen_defect": case["oracle_defect"], "oracle_defect": None,
           "key_only": "clear" if REQUIRED[family] <= flat.keys() else "defect",
           "regex": "defect" if violates(family, flat, flat) else "clear", "cir": "unknown", "errors": []}
    host = {key: value for key, value in case["host"].items() if value is not None}
    rendered = reference(compose, distro, folder, files, host)
    row["reference_exit"] = rendered.returncode
    if rendered.returncode:
        row["errors"].append("reference_failed")
        row["reference_stderr"] = rendered.stderr.decode("utf-8", errors="replace")[-400:]
    else:
        services = json.loads(rendered.stdout)["services"]
        inputs = {service: services[service].get("environment", {}) for service in ("api", "worker")}
        row["rendered_environment"] = inputs
        row["oracle_defect"] = violates(family, inputs["api"], inputs["worker"])
        if row["oracle_defect"] != row["frozen_defect"]:
            row["errors"].append("reference_disagrees_with_frozen_label")
    scanned = subprocess.run([binary, "scan", ".", "--scenario", "scenario.json", "--rules", "rules.json",
                              "--format", "json", "--fail-on", "never"], cwd=folder, capture_output=True, timeout=15)
    row["scan_exit"] = scanned.returncode
    if scanned.returncode:
        row["errors"].append("scan_failed")
        return row
    report = json.loads(scanned.stdout)
    findings = [item for item in report["findings"] if item["rule"] == row["rule"] and item["rule_id"] == family]
    proven = [item for item in findings if item["status"] == "proven_in_model"]
    row["cir"] = "defect" if proven else ("unknown" if findings or report["issues"] else "clear")
    row["issues"] = [{"kind": issue["kind"], "path": issue.get("path")} for issue in report["issues"]]
    row["findings"] = findings
    covered = sorted({(span["path"], span["line"]) for item in proven for span in item["sources"]
                      if span["path"] in raw and 0 <= span["start_byte"] < span["end_byte"] <= len(raw[span["path"]])})
    row["covered_evidence"] = covered
    expected = {tuple(item) for item in case.get("evidence", [])}
    row["source_exact"] = expected <= set(covered) if proven else None
    return row


def summarize(rows):
    agreed = [row for row in rows if row["oracle_defect"] == row["frozen_defect"] and not row["errors"]]
    return {"cases": len(rows), "agreed": len(agreed),
            "metrics": {mode: metrics(agreed, mode) for mode in ("key_only", "regex", "cir")} if agreed else {}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--compose", type=Path)
    group.add_argument("--wsl-distro")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    compose = args.compose.resolve(strict=True) if args.compose else None
    freeze = subprocess.check_output(["git", "log", "--diff-filter=A", "--format=%H", "--", FIXTURE],
                                     cwd=ROOT, text=True, timeout=15).strip()
    if not freeze or subprocess.run(["git", "diff", "--quiet", freeze, "--", FIXTURE, PROTOCOL, SHARED],
                                    cwd=ROOT, timeout=15).returncode:
        parser.error("Use the frozen protocol, case manifest and evaluator.")
    pinned = (ROOT / FIXTURE).read_bytes()
    fixture = json.loads(pinned)
    with tempfile.TemporaryDirectory(prefix="cw-contract-release-") as directory:
        root = Path(directory)
        build = version(compose, args.wsl_distro, root)
        if not build.startswith(fixture["compose_version"]):
            parser.error(f"Compose {fixture['compose_version']} is required, found {build!r}.")
        rows = []
        for case in fixture["cases"]:
            folder = root / case["id"]
            folder.mkdir()
            rows.append(evaluate(binary, compose, args.wsl_distro, case, folder))
    supported = [row for row in rows if row["supported"]]
    summary = {"all": summarize(rows), "supported": summarize(supported),
               "families": {family: summarize([row for row in rows if row["family"] == family]) for family in CODES},
               "mechanisms": {name: summarize([row for row in rows if row["mechanism"] == name])
                              for name in dict.fromkeys(row["mechanism"] for row in rows)}}
    quality = summary["supported"]["metrics"].get("cir", {})
    complete = all(not row["errors"] for row in rows)
    exact = all(row["source_exact"] for row in rows if row["cir"] == "defect")
    unsupported_retained = all(row["cir"] == "unknown" for row in rows if not row["supported"])
    legal_clear = all(row["cir"] == "clear" for row in supported if not row["frozen_defect"])
    threshold = fixture["thresholds"]
    passed = (complete and exact and unsupported_retained and legal_clear
              and (quality.get("precision") or 0) >= threshold["precision"]
              and (quality.get("recall") or 0) >= threshold["recall"])
    receipt = {"schema_version": "configwitness-contract-release-receipt/1", "compose_build": build,
               "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"), "platform": platform.platform(),
               "python": platform.python_version(), "fixture_sha256": hashlib.sha256(pinned).hexdigest(),
               "fixture_commit": freeze,
               "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
               "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "thresholds": threshold,
               "complete": complete, "source_exact": exact, "unsupported_retained": unsupported_retained,
               "legal_clear": legal_clear, "passed": passed, "summary": summary, "cases": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(json.dumps({"passed": passed, "complete": complete, "source_exact": exact, "legal_clear": legal_clear,
                      "unsupported_retained": unsupported_retained, "supported": summary["supported"]}, indent=2))
    return int(not passed)


if __name__ == "__main__":
    raise SystemExit(main())
