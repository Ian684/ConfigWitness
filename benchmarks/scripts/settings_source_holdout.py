"""Compare frozen CW002 source/validation cases with pinned Pydantic Settings."""

import argparse
from datetime import datetime, timezone
import hashlib
from importlib.metadata import version
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile

from holdout import metrics
from run import ROOT


FIXTURE = "benchmarks/fixtures/settings-source-holdout.json"
PROTOCOL = "benchmarks/fixtures/SETTINGS_SOURCE_HOLDOUT.md"
REFERENCE = """
import json
import runpy
import sys
from pydantic import ValidationError

model = runpy.run_path(sys.argv[1])["Settings"]
try:
    print(json.dumps({"value": getattr(model(), sys.argv[2]), "errors": []}))
except ValidationError as failure:
    print(json.dumps({"errors": [(row["loc"], row["type"]) for row in failure.errors()]}))
"""
COMMAND = ["scan", ".", "--scenario", "scenario.json", "--format", "json", "--fail-on", "never"]
KINDS = {bool: "boolean", int: "integer", str: "string"}


def source(case):
    field = case["field"]
    assert re.fullmatch(r"[a-z][a-z_]*", field) and case["type"] in ("bool", "int", "bool | None")
    aliases = case["aliases"]
    assert all(re.fullmatch(r"[A-Za-z][A-Za-z_]*", alias) for alias in aliases)
    options = []
    for bound, arg in (("minimum", "ge"), ("maximum", "le")):
        if bound in case:
            assert type(case[bound]) is int
            options.append(f"{arg}={case[bound]}")
    if aliases:
        alias = repr(aliases[0]) if len(aliases) == 1 else "AliasChoices(" + ", ".join(map(repr, aliases)) + ")"
        options.append("validation_alias=" + alias)
    default = case["default"]
    assert type(default) in (bool, int, str, type(None))
    arguments = ", ".join([repr(default), *options])
    prefix = case.get("prefix", "")
    assert re.fullmatch(r"[A-Za-z_]*", prefix)
    settings = f"env_ignore_empty={bool(case.get('ignore_empty'))}"
    if "prefix" in case or "case_sensitive" in case:
        settings += f", env_prefix={prefix!r}"
    if "case_sensitive" in case:
        settings += f", case_sensitive={bool(case['case_sensitive'])}"
    return ("from pydantic import AliasChoices, Field\n"
            "from pydantic_settings import BaseSettings, SettingsConfigDict\n"
            "class Settings(BaseSettings):\n"
            f"    model_config = SettingsConfigDict({settings})\n"
            f"    {field}: {case['type']} = Field({arguments})\n").encode("ascii")


def write_inputs(case, workspace, settings_version):
    workspace.mkdir()
    source_file = workspace / "settings.py"
    source_file.write_bytes(source(case))
    names = case["aliases"] or [case.get("prefix", "") + case["field"].upper()]
    bindings = []
    for name in case.get("process_names", names):
        if name in case.get("hidden", []):
            continue
        value = ({"state": "known", "value": {"type": "string", "value": case["env"][name]}} if name in case["env"]
                 else {"state": "missing"})
        bindings.append({"key": {"scope": "process", "owner": source_file.name, "name": name}, "value": value})
    metadata = {"schema_version": "configwitness-environment/1", "bindings": bindings}
    scenario = {"schema_version": "configwitness-scenario/1", "id": "settings-holdout", "platform": case.get("platform", "linux"),
                "compose_files": [], "env_files": [], "profiles": [], "environment_ref": "environment.json",
                "versions": {"pydantic-settings": settings_version}, "assumptions": [], "secret_policy": "symbolic",
                "limits": {"files": 20, "bytes_per_file": 65536, "depth": 4}}
    (workspace / "environment.json").write_bytes(json.dumps(metadata, indent=2).encode("ascii"))
    (workspace / "scenario.json").write_bytes(json.dumps(scenario).encode("ascii"))
    return source_file, names


def text_baseline(case, names):
    raw = next((case["env"][name] for name in names if name in case["env"] and name not in case.get("hidden", [])),
               case["default"])
    if raw is None and "None" in case["type"]:
        return "clear"
    pattern = r"[+-]?[0-9]+" if case["type"] == "int" else r"true|false"
    return "clear" if re.fullmatch(pattern, str(raw).lower()) else "defect"


def wire_value(value):
    if value is None:
        return {"state": "null"}
    return {"state": "known", "value": {"type": KINDS[type(value)], "value": value}}


def measure(binary, case, workspace, settings_version):
    source_file, names = write_inputs(case, workspace, settings_version)
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR", "PYTHONPATH") if key in os.environ}
    row = {"case": case["id"], "family": case["family"], "expected_error": case["error"],
           "expected_scanner": case["scanner"], "oracle_defect": None, "cir": "unknown", "errors": [],
           "key_only": "clear" if case["default"] is not None or any(name in case["env"] for name in names) else "defect",
           "regex": text_baseline(case, names)}
    try:
        reference = subprocess.run([sys.executable, "-P", "-s", "-c", REFERENCE, source_file, case["field"]],
                                   cwd=workspace, env={**env, **case["env"]}, capture_output=True, timeout=15)
        row["oracle_exit"] = reference.returncode
        if reference.returncode:
            row["errors"].append("reference_failed")
            return row
        oracle = json.loads(reference.stdout)
        row["oracle"] = oracle
        row["oracle_defect"] = bool(oracle["errors"])
        expected = [case["error"]] if case["error"] else []
        if [kind for _, kind in oracle["errors"]] != expected:
            row["errors"].append("reference_disagrees_with_frozen_label")
        scanned = subprocess.run([binary, *COMMAND], cwd=workspace, capture_output=True, timeout=15)
        row["scan_exit"] = scanned.returncode
        if scanned.returncode:
            row["errors"].append("scan_failed")
            return row
        report = json.loads(scanned.stdout)
        field = next((item for item in report["values"] if item["key"]["scope"] == "app_settings"
                      and item["key"]["name"] == case["field"]), None)
        proven = [item for item in report["findings"] if item["rule"] == "CW002" and item["status"] == "proven_in_model"]
        row["scanner_value"] = field["value"] if field else None
        row["findings"] = proven
        if proven:
            row["cir"] = "defect"
            for item in proven:
                if {span["path"] for span in item["sources"]} != {"settings.py", "environment.json"}:
                    row["errors"].append("incorrect_source_files")
                    continue
                for span in item["sources"]:
                    data = (workspace / span["path"]).read_bytes()
                    length = span["end_byte"] - span["start_byte"]
                    if not (length > 0 and 0 <= span["start_byte"] < span["end_byte"] <= len(data)
                            and data.count(b"\n", 0, span["start_byte"]) + 1 == span["line"]):
                        row["errors"].append("incorrect_source_span")
        elif field and field["value"]["state"] in ("known", "null"):
            row["cir"] = "clear"
        if row["cir"] != case["scanner"]:
            row["errors"].append("scanner_disagrees_with_frozen_label")
        if row["cir"] == "defect" and len(proven) != 1:
            row["errors"].append("unexpected_diagnostic_count")
        if row["cir"] == "clear" and (row["oracle_defect"] or field["value"] != wire_value(oracle["value"])):
            row["errors"].append("scanner_value_differs_from_reference")
    except (subprocess.TimeoutExpired, ValueError, KeyError, TypeError) as error:
        row["errors"].append(type(error).__name__)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, default=Path(FIXTURE))
    parser.add_argument("--protocol", type=Path, default=Path(PROTOCOL))
    args = parser.parse_args()
    fixture_path, protocol_path = [(ROOT / path).resolve().relative_to(ROOT).as_posix()
                                   for path in (args.fixture, args.protocol)]
    frozen = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", fixture_path, protocol_path], cwd=ROOT, text=True,
    ).strip()
    if not frozen or subprocess.run(["git", "diff", "--quiet", "HEAD", "--", fixture_path, protocol_path], cwd=ROOT).returncode:
        parser.error("Commit the frozen labels before evaluation.")
    fixture_bytes = (ROOT / fixture_path).read_bytes()
    fixture = json.loads(fixture_bytes)
    if fixture.get("reference_platform", platform.system()) != platform.system():
        parser.error("The frozen reference requires a different host platform.")
    if fixture.get("python", platform.python_version()) != platform.python_version():
        parser.error("The frozen Python version is required.")
    if version("pydantic") != fixture["pydantic"] or version("pydantic-settings") != fixture["pydantic_settings"]:
        parser.error("The frozen reference versions are required.")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="cw-settings-holdout-") as directory:
        rows = [measure(binary, case, Path(directory) / case["id"], fixture["pydantic_settings"])
                for case in fixture["cases"]]
    labeled = [row for row in rows if row["expected_scanner"] != "unknown" and row["oracle_defect"] is not None]
    families = sorted({row["family"] for row in labeled})
    summary = {"cases": len(rows), "supported": len(labeled),
               "expected_unknown": sum(row["expected_scanner"] == "unknown" for row in rows),
               "metrics": {key: metrics(labeled, key) for key in ("key_only", "regex", "cir")} if labeled else {},
               "by_family": {family: metrics([row for row in labeled if row["family"] == family], "cir")
                             for family in families},
               "passed": all(not row["errors"] for row in rows)}
    result = {"schema_version": "configwitness-settings-source-holdout-receipt/1",
              "timestamp_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "python": platform.python_version(), "platform": platform.platform(),
              "pydantic": fixture["pydantic"], "pydantic_settings": fixture["pydantic_settings"],
              "fixture_commit": frozen, "fixture_sha256": hashlib.sha256(fixture_bytes).hexdigest(),
              "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "scanner_command": ["configwitness", *COMMAND], **summary, "results": rows}
    with args.out.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2)
        output.write("\n")
    print(json.dumps(summary, indent=2))
    return int(not summary["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
