"""Evaluate the frozen CW004 fixtures with pinned Compose and two simple baselines."""

import argparse
from datetime import datetime, timezone
from functools import partial
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile

from holdout import metrics


ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "benchmarks/fixtures/compose-cw004-holdout.json"
PROTOCOL = ROOT / "benchmarks/fixtures/COMPOSE_HOLDOUT.md"
MARKER = "cw-reference-required"
SCORES = ("key_only", "regex", "cir")
ENVIRONMENT_FAMILIES = {"sequence-environment-value", "sibling-service-isolation", "included-project-boundary"}


def write_case(directory, case):
    names = set(re.findall(r"\$\{([A-Z_][A-Z_0-9]*)", case["expression"]))
    declared = names.difference(case["undeclared"])
    host = case["host"]
    service = {"image": "synthetic:test"}
    services = {"api": service}
    project = {"services": services}
    environment_path = directory / "blue.env"
    source_path = directory / "compose.json"
    if case["family"] == "published-port-selection":
        service["ports"] = [case["expression"] + ":8080"]
        if "service_value" in case:
            service["environment"] = {"PUBLISH_PORT": case["service_value"]}
    elif case["family"] == "environment-file-selection":
        service["env_file"] = [case["expression"]]
        environment_path.write_text("DETAIL=fixture\n", encoding="ascii")
    elif case["family"] == "required-service-env-file-content":
        service["env_file"] = [{"path": "blue.env", "format": "raw"}] if case.get("raw") else ["blue.env"]
        environment_path.write_text(f"DETAIL={case['expression']}\n", encoding="ascii")
        source_path = environment_path
    elif case["family"] == "profile-name-selection":
        services["auxiliary"] = {"image": "synthetic:test", "profiles": [case["expression"]]}
    elif case["family"] == "sequence-environment-value":
        service["environment"] = ["DETAIL=" + case["expression"]]
    elif case["family"] == "sibling-service-isolation":
        service["environment"] = {"DETAIL": case["expression"]}
        services["observer"] = {"image": "synthetic:test", "environment": {case["neighbor_key"]: "neighbor-only"}}
    elif case["family"] == "included-project-boundary":
        source_path = directory / "consumer.json"
        source_path.write_text(json.dumps({"services": {"api": {
            **service, "environment": {"DETAIL": case["expression"]},
        }}}), encoding="ascii")
        project = {"include": ["consumer.json"], "services": {"root": {"image": "synthetic:test"}}}
    else:
        raise ValueError("Unknown fixture family")
    compose = json.dumps(project, indent=2)
    compose_path = directory / "compose.json"
    compose_path.write_text(compose, encoding="ascii")
    bindings = [{
        "key": {"scope": "host_interpolation", "owner": "holdout", "name": name},
        "value": (
            {"state": "redacted"} if name in case.get("masked", ()) else
            {"state": "known", "value": {"type": "string", "value": host[name]}} if name in host else
            {"state": "missing"}
        ),
    } for name in sorted(declared)]
    metadata = {"schema_version": "configwitness-environment/1", "bindings": bindings}
    (directory / "metadata.json").write_text(json.dumps(metadata), encoding="utf-8")
    scenario = {
        "schema_version": "configwitness-scenario/1", "id": "holdout", "platform": "linux",
        "compose_files": ["compose.json"], "env_files": ["blue.env"] if "env_file" in service else [],
        "profiles": ["blue"], "environment_ref": "metadata.json", "versions": {"compose": "2.40.3"},
        "assumptions": [], "secret_policy": "symbolic",
        "limits": {"files": 20, "bytes_per_file": 131072, "depth": 4},
    }
    (directory / "scenario.json").write_text(json.dumps(scenario), encoding="utf-8")
    flat = set(re.findall(r'"([A-Z_][A-Z_0-9]*)"\s*:', compose))
    supplied = declared.intersection(host).difference(case.get("masked", ()))
    return (
        source_path.name, source_path.read_bytes(), "clear" if names <= supplied else "defect",
        "clear" if names <= supplied | flat else "defect",
    )


def reference(distro, directory, args, host):
    wsl = shutil.which("wsl")
    if not wsl:
        raise SystemExit("WSL is required for the pinned Ubuntu Compose reference build")
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR") if key in os.environ}
    project = subprocess.check_output([
        wsl, "-d", distro, "--cd", "/", "--exec", "wslpath", "-a", directory.as_posix(),
    ], cwd=ROOT, env=env, encoding="utf-8", timeout=15).strip()
    command = [
        wsl, "-d", distro, "--cd", "/", "--exec", "/usr/bin/env", "-i",
        "PATH=/usr/bin:/bin", f"DOCKER_CONFIG={project}/docker-config", "COMPOSE_DISABLE_ENV_FILE=1",
        *(f"{key}={value}" for key, value in sorted(host.items())),
        "/usr/bin/docker", "compose", "--project-directory", project, "-f", f"{project}/compose.json", *args,
    ]
    return subprocess.run(command, cwd=ROOT, env=env, capture_output=True, timeout=30)


def native_reference(compose, directory, args, host):
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR") if key in os.environ}
    env.update(host)
    env.update(DOCKER_CONFIG=str(directory / "docker-config"), COMPOSE_DISABLE_ENV_FILE="1")
    return subprocess.run([compose, "--project-directory", directory, "-f", directory / "compose.json", *args],
                          cwd=directory, env=env, capture_output=True, timeout=30)


def measure(binary, oracle_command, case, directory):
    evidence_path, content, key_only, regex = write_case(directory, case)
    row = {
        "case": case["id"], "family": case["family"], "supported": case["supported"],
        "expected_defect": case["oracle_defect"], "oracle_defect": None,
        "key_only": key_only, "regex": regex, "cir": "unknown", "has_expected_span": False, "errors": [],
    }
    try:
        oracle = oracle_command(directory, [
            "-p", "cw-holdout", "--profile", "blue", "config", "--format", "json",
        ], case["host"])
        row["oracle_exit"] = oracle.returncode
        if oracle.returncode == 0:
            row["oracle_defect"] = False
            if "reference_value" in case:
                value = json.loads(oracle.stdout)["services"]["api"]["environment"].get("DETAIL")
                row["reference_value_matched"] = value == case["reference_value"]
                if not row["reference_value_matched"]:
                    row["errors"].append("unexpected_reference_value")
        elif MARKER.encode("ascii") in oracle.stderr:
            row["oracle_defect"] = True
            required_name = case.get("reference_required_input", case.get("required_input"))
            if required_name:
                required = f"required variable {required_name} is missing a value"
                if required.encode("ascii") not in oracle.stderr:
                    row["errors"].append("unexpected_reference_required_input")
        else:
            row["errors"].append("unexpected_reference_exit")
    except subprocess.TimeoutExpired:
        row["errors"].append("reference_timeout")
    except (KeyError, TypeError, ValueError):
        row["errors"].append("invalid_reference_model")
    if row["oracle_defect"] is not None and row["oracle_defect"] != row["expected_defect"]:
        row["errors"].append("reference_disagrees_with_frozen_label")

    command = [
        binary, "scan", directory, "--scenario", directory / "scenario.json", "--format", "json", "--fail-on", "never",
    ]
    try:
        result = subprocess.run(command, cwd=directory, capture_output=True, timeout=15)
        row["scanner_exit"] = result.returncode
        if result.returncode != 0:
            row["errors"].append("scanner_failed")
            return row
        report = json.loads(result.stdout)
    except subprocess.TimeoutExpired:
        row["errors"].append("scanner_timeout")
        return row
    except (UnicodeError, json.JSONDecodeError):
        row["errors"].append("invalid_scanner_json")
        return row

    # Literal env_file values can legitimately contain the marker. Redaction
    # applies to failure diagnostics, while the historical suites keep their check.
    checks_diagnostic = evidence_path == "compose.json" or row["oracle_defect"] is True
    if checks_diagnostic and MARKER.encode("ascii") in result.stdout + result.stderr:
        row["errors"].append("reference_marker_exposed")
    findings = [finding for finding in report["findings"] if finding["rule"] == "CW004"]
    states = sorted({finding["status"] for finding in findings})
    row["finding_statuses"] = states
    issues = [issue["kind"] for issue in report["issues"] if issue["path"] in ("compose.json", evidence_path)]
    row["compose_issues"] = issues
    if "proven_in_model" in states:
        row["cir"] = "defect"
    elif "inconclusive" not in states and not issues:
        row["cir"] = "clear"
    if case["family"] in ENVIRONMENT_FAMILIES:
        destination = {"scope": "service", "owner": "api", "name": "DETAIL"}
        values = [entry["value"] for entry in report["values"] if entry["key"] == destination]
        value = values[0] if len(values) == 1 else {}
        row["destination_state"] = value.get("state")
        if row["cir"] == "clear" and row["destination_state"] in ("unknown", "redacted"):
            row["cir"] = "unknown"
        if "destination_state" in case and row["destination_state"] != case["destination_state"]:
            row["errors"].append("unexpected_destination_state")
        if "scanner_value" in case and value.get("value", {}).get("value") != case["scanner_value"]:
            row["errors"].append("unexpected_scanner_value")
        if case.get("masked") and any(
            case["host"][name].encode("ascii") in result.stdout + result.stderr for name in case["masked"]
        ):
            row["errors"].append("masked_fixture_value_exposed")
        row["reference_span_required"] = case.get("evidence_required", True)
    evidence_findings = findings
    if case["family"] in ENVIRONMENT_FAMILIES and "required_input" in case:
        evidence_findings = [finding for finding in findings if any(
            key["scope"] == "host_interpolation" and key["name"] == case["required_input"]
            for key in finding["keys"]
        )]
    row["has_expected_span"] = any(
        span["path"] == evidence_path
        and case["expression"].encode("ascii") in content[span["start_byte"]:span["end_byte"]]
        for finding in evidence_findings for span in finding["sources"]
    )
    if "scanner_outcome" in case and row["cir"] != case["scanner_outcome"]:
        row["errors"].append("unexpected_scanner_outcome")
    if "required_input" in case and not any(
        key["scope"] == "host_interpolation" and key["name"] == case["required_input"]
        for finding in findings for key in finding["keys"]
    ):
        row["errors"].append("unexpected_scanner_required_input")
    if evidence_path != "compose.json":
        row["expected_evidence_path"] = evidence_path
    return row


def summarize(rows):
    valid = [row for row in rows if row["oracle_defect"] is not None
             and row["oracle_defect"] == row["expected_defect"]]
    return {
        "cases": len(rows), "with_oracle_label": len(valid),
        "metrics": {key: metrics(valid, key) if valid else None for key in SCORES},
    }


def report_for(binary, distro, fixture_path=FIXTURE, protocol_path=PROTOCOL, *, compose=None):
    for path in (fixture_path, protocol_path):
        subprocess.run(["git", "ls-files", "--error-unmatch", "--", path],
                       cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["git", "diff", "--quiet", "HEAD", "--", path], cwd=ROOT, check=True)
    fixture_commit = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", fixture_path], cwd=ROOT, text=True,
    ).strip()
    if not fixture_commit:
        raise SystemExit("The fixture must have been committed before measurement")
    project_commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    dirty = bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT).strip())
    data = fixture_path.read_bytes()
    fixture = json.loads(data)
    pins = json.loads((ROOT / "docs/semantics/oracle-versions.json").read_bytes())
    oracle_command = partial(native_reference, compose) if compose else partial(reference, distro)
    reference_version = pins["compose"] if compose else fixture["compose_version"]
    with tempfile.TemporaryDirectory(prefix="cw-compose-oracle-") as directory:
        version = oracle_command(Path(directory), ["version", "--short"], {})
    oracle_build = version.stdout.decode("utf-8").strip().removeprefix("v")
    if version.returncode != 0 or oracle_build != reference_version:
        raise SystemExit("Cannot verify the exact Compose reference build")

    rows = []
    for case in fixture["cases"]:
        with tempfile.TemporaryDirectory(prefix="cw-compose-case-") as directory:
            rows.append(measure(binary, oracle_command, case, Path(directory)))
    families = sorted({row["family"] for row in rows})
    summary = {
        "all": summarize(rows),
        "supported": summarize([row for row in rows if row["supported"]]),
        "family": {family: summarize([row for row in rows if row["family"] == family]) for family in families},
    }
    supported = summary["supported"]["metrics"]["cir"]
    score_passed = supported is not None and all(
        supported[key] is not None and supported[key] >= threshold
        for key, threshold in fixture["thresholds"].items()
    )
    evidence_misses = [
        row["case"] for row in rows
        if row["oracle_defect"] and row.get("reference_span_required", True) and not row["has_expected_span"]
    ]
    errors = [row["case"] for row in rows if row["errors"]]
    return {
        "schema_version": "configwitness-compose-holdout-receipt/1",
        "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "oracle": oracle_build, "fixture_commit": fixture_commit, "source_commit": project_commit,
        "native_compose_sha256": hashlib.sha256(compose.read_bytes()).hexdigest() if compose else None,
        "working_tree_dirty": dirty, "fixture_sha256": hashlib.sha256(data).hexdigest(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "scope": {"rule": fixture["rule"], "split": fixture["split"], "source": fixture["source"]},
        "host": {"platform": platform.platform(), "architecture": platform.machine(),
                 "logical_cpus": os.cpu_count(), "python": platform.python_version()},
        "commands": {"reference": ("docker-compose" if compose else "docker compose")
                                   + " --profile blue -f compose.json config --format json",
                     "scanner": "configwitness scan --scenario scenario.json --format json --fail-on never"},
        "summary": summary, "thresholds": fixture["thresholds"], "supported_metrics_passed": score_passed,
        "evaluation_complete": not errors,
        "evidence_misses": evidence_misses, "execution_errors": errors, "cases": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, default=FIXTURE)
    parser.add_argument("--protocol", type=Path, default=PROTOCOL)
    parser.add_argument("--wsl-distro", default=os.environ.get("CW_COMPOSE_WSL_DISTRO"))
    parser.add_argument("--compose", type=Path, help="Use a pinned native Compose executable")
    args = parser.parse_args()
    if not args.wsl_distro and not args.compose:
        parser.error("Select a native --compose executable or a --wsl-distro")
    report = report_for(
        args.binary.resolve(strict=True), args.wsl_distro,
        args.fixture.resolve(strict=True), args.protocol.resolve(strict=True),
        compose=args.compose.resolve(strict=True) if args.compose else None,
    )
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    print(json.dumps({key: report[key] for key in (
        "summary", "supported_metrics_passed", "evidence_misses", "execution_errors",
    )}, indent=2))
    return 2 if report["execution_errors"] else int(not report["supported_metrics_passed"] or bool(report["evidence_misses"]))


if __name__ == "__main__":
    raise SystemExit(main())
