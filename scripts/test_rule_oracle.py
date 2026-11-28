"""Compare supported CW002 default checks with pinned Pydantic Settings."""
from importlib.metadata import version
import json
import os
from pathlib import Path
import runpy
import subprocess
from unittest.mock import patch

from pydantic import TypeAdapter, ValidationError
import pytest


ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "fixtures" / "workspace"


@pytest.fixture(scope="module")
def binary():
    executable = "configwitness.exe" if os.name == "nt" else "configwitness"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return Path(os.environ.get("CW_TEST_BIN", target / "debug" / executable)).resolve(strict=True)


def write_declared_settings_scenario(folder, *, platform="linux"):
    scenario = json.loads((WORKSPACE / "scenario-testing.json").read_bytes())
    scenario.update(id="pydantic-env-oracle", platform=platform, compose_files=[], env_files=[], environment_ref="environment.json",
                    image_metadata_ref=None, versions={"pydantic-settings": "2.10.1"})
    scenario_path = folder / "scenario.json"
    scenario_path.write_text(json.dumps(scenario), encoding="utf-8")
    return scenario_path


@pytest.mark.parametrize(
    "declaration,config,expected_error,supported",
    [
        ("int = Field(0, ge=1, le=65535)", "", "greater_than_equal", True),
        ("int = Field(65536, ge=1, le=65535)", "", "less_than_equal", True),
        ("int = Field(1, ge=1, le=65535)", "", None, True),
        ("int = Field(65535, ge=1, le=65535)", "", None, True),
        ("int = Field(19, le=20)", "", None, True),
        ("str = 5", "", "string_type", True),
        ("str = True", "", "string_type", True),
        ('str = "true"', "", None, True),
        ("int = Field(0, gt=0)", "", "greater_than", False),
        ("str = 5", "model_config = SettingsConfigDict(validate_default=False)", None, False),
        ("int = Field(-20, ge=-10)", "", "greater_than_equal", True),
        ("int = Field(-1, le=-2)", "", "less_than_equal", True),
        ("int = Field(-9_223_372_036_854_775_808, ge=-9223372036854775808)", "", None, True),
        ("int = Field(+ 1_000, le=+999)", "", "less_than_equal", True),
        ("int = Field(1_000, ge=999, le=1_000)", "", None, True),
        ("str = -5", "", "string_type", True),
        ("int = -9223372036854775809", "", None, False),
        ('int = Field("21.0", ge=21)', "", None, True),
        ('int = Field("-2", le=-3)', "", "less_than_equal", True),
    ],
    ids=[
        "below-lower-bound", "above-upper-bound", "inclusive-lower-bound",
        "inclusive-upper-bound", "upper-bound-only", "integer-to-string",
        "boolean-to-string", "string-default", "exclusive-bound-outside-subset",
        "disabled-validation-outside-subset",
        "negative-lower-bound", "negative-upper-bound", "int64-minimum",
        "positive-sign-space", "digit-separators", "negative-integer-to-string", "out-of-range-literal",
        "string-default-coerced-at-minimum", "string-default-coerced-before-bound-error",
    ],
)
def test_cw002_default_matches_reference(binary, tmp_path, declaration, config, expected_error, supported):
    assert version("pydantic") == "2.11.7"
    assert version("pydantic-settings") == "2.10.1"
    # The program consists exclusively of the trusted declarations above.
    source = tmp_path / "settings.py"
    source.write_text(
        "from pydantic import Field\n"
        "from pydantic_settings import BaseSettings, SettingsConfigDict\n"
        "class Settings(BaseSettings):\n"
        f"    sample: {declaration}\n"
        + (f"    {config}\n" if config else ""),
        encoding="utf-8",
    )
    with patch.dict(os.environ, {}, clear=True):
        settings = runpy.run_path(str(source))["Settings"]
        if expected_error:
            with pytest.raises(ValidationError) as failure:
                settings()
            assert [(error["loc"], error["type"]) for error in failure.value.errors()] == [
                (("sample",), expected_error),
            ]
        else:
            expected_value = settings().sample

    report = json.loads(subprocess.check_output(
        [binary, "scan", tmp_path, "--format", "json", "--fail-on", "never"], cwd=ROOT, timeout=10,
    ))
    proven = [finding for finding in report["findings"]
              if finding["rule"] == "CW002" and finding["status"] == "proven_in_model"]
    if supported and expected_error:
        assert len(proven) == 1
        assert proven[0]["sources"][0]["path"] == "settings.py"
        assert proven[0]["sources"][0]["line"] == 4
    else:
        assert not proven
    gaps = [issue for issue in report["issues"]
            if issue["kind"] == "unsupported_source" and issue["path"] == "settings.py"]
    assert bool(gaps) == (not supported), gaps
    if supported and expected_error is None:
        field = next(item for item in report["values"]
                     if item["key"]["scope"] == "app_settings" and item["key"]["name"] == "sample")
        assert field["value"] == {"state": "known", "value": {
            "type": "integer" if type(expected_value) is int else "string", "value": expected_value,
        }}


@pytest.mark.parametrize("case_sensitive", [True, False], ids=["exact-case", "folded-case"])
@pytest.mark.parametrize("primary,secondary,ignore_empty", [
    ("new", "old", False), (None, "old", False), (None, None, False),
    ("", "old", False), ("", "old", True), ("", None, True),
    pytest.param(..., "old", False, id="primary-undisclosed"),
    pytest.param("only-synthetic-canary", "old", False, id="primary-redacted"),
    pytest.param("only-synthetic-canary", "old", True, id="redacted-possibly-empty"),
])
def test_pydantic_declared_string_environment_precedence(binary, tmp_path, primary, secondary, ignore_empty, case_sensitive):
    assert version("pydantic-settings") == "2.10.1"
    source = tmp_path / "settings.py"
    source.write_text(
        "from pydantic import AliasChoices, Field\n"
        "from pydantic_settings import BaseSettings, SettingsConfigDict\n"
        "class Settings(BaseSettings):\n"
        f"    model_config = SettingsConfigDict(case_sensitive={case_sensitive}, env_ignore_empty={ignore_empty})\n"
        '    flavor: str = Field("default", validation_alias=AliasChoices("NEW_FLAVOR", "OLD_FLAVOR"))\n',
        encoding="utf-8",
    )
    primary_name = "NEW_FLAVOR" if case_sensitive else "new_flavor"
    secondary_name = "OLD_FLAVOR" if case_sensitive else "Old_Flavor"
    declared = {secondary_name: secondary}
    if primary is not ...:
        declared[primary_name] = primary
    with patch.dict(os.environ, {name: value for name, value in declared.items() if value is not None}, clear=True):
        settings = runpy.run_path(str(source))["Settings"]
        expected = settings().flavor
        if primary is ...:
            os.environ["NEW_FLAVOR"] = "another-possible-input"
            assert settings().flavor != expected

    scenario_path = write_declared_settings_scenario(tmp_path)
    metadata = {
        "schema_version": "configwitness-environment/1", "bindings": [{
            "key": {"scope": "process", "owner": "settings.py", "name": name},
            "value": ({"state": "missing"} if value is None else
                      {"state": "redacted"} if value == "only-synthetic-canary" else
                      {"state": "known", "value": {"type": "string", "value": value}}),
        } for name, value in declared.items()],
    }
    metadata_path = tmp_path / "environment.json"
    metadata_path.write_text(json.dumps(metadata), encoding="utf-8")
    command = [
        binary, "scan", tmp_path, "--scenario", scenario_path, "--format", "json", "--fail-on", "never",
    ]
    output = subprocess.check_output(command, cwd=ROOT, timeout=10)
    result = json.loads(output)
    field = next(item for item in result["values"] if item["key"]["scope"] == "app_settings"
                 and item["key"]["name"] == "flavor")
    dependencies = [edge for edge in result["dependencies"] if edge["to"] == field["key"]]
    if primary is ...:
        assert field["value"]["state"] == "unknown"
        assert all(edge["guard"] == "unknown" for edge in dependencies)
        return
    if primary == "only-synthetic-canary":
        assert field["value"]["state"] == "redacted"
        assert b"only-synthetic-canary" not in output
        if ignore_empty:
            assert all(edge["guard"] == "unknown" for edge in dependencies)
        return
    assert field["value"] == {"state": "known", "value": {"type": "string", "value": expected}}
    assert any(source["definition"]["precedence_rule"] == "pydantic/declared-default" for source in field["candidates"])
    if expected != "default":
        winner = next(source["definition"] for source in field["candidates"] if source["status"] == "selected")
        assert winner["precedence_rule"] == "pydantic/declared-environment"
        assert winner["source"]["path"] == "environment.json"
        dependency = next(edge for edge in dependencies if edge["guard"] == "true_in_model")
        assert dependency["from"]["name"] == (primary_name if expected == primary else secondary_name)

    if not case_sensitive and primary == "new" and not ignore_empty:
        metadata["bindings"].append({
            "key": {"scope": "process", "owner": "settings.py", "name": "New_Flavor"},
            "value": {"state": "known", "value": {"type": "string", "value": "different"}},
        })
        metadata_path.write_text(json.dumps(metadata), encoding="utf-8")
        ambiguous = json.loads(subprocess.check_output(command, cwd=ROOT, timeout=10))
        field = next(item for item in ambiguous["values"] if item["key"]["scope"] == "app_settings"
                     and item["key"]["name"] == "flavor")
        assert field["value"]["state"] == "unknown"
        assert not any(edge["to"] == field["key"] and edge["guard"] == "true_in_model"
                       for edge in ambiguous["dependencies"])


@pytest.mark.parametrize("aliases,declared,ignore_empty,expected,selected", [
    (("FEATURE_MODE",), {"feAture_mode": "enabled"}, False, "enabled", "feAture_mode"),
    (("feature_mode",), {"FEATURE_MODE": "enabled"}, False, "default", None),
    (("Feature_Mode", "LEGACY_MODE"), {"Feature_Mode": "ignored", "legacy_mode": "old"}, False, "old", "legacy_mode"),
    (("FEATURE_MODE", "LEGACY_MODE"), {"feature_mode": None, "legacy_mode": "old"}, False, "old", "legacy_mode"),
    (("FEATURE_MODE", "LEGACY_MODE"), {"feature_mode": "", "legacy_mode": "old"}, True, "old", "legacy_mode"),
], ids=["uppercase-key", "lowercase-alias", "mixed-alias", "missing-primary", "ignored-empty"])
def test_pydantic_windows_exact_aliases_use_canonical_environment_keys(
    binary, tmp_path, aliases, declared, ignore_empty, expected, selected
):
    assert version("pydantic-settings") == "2.10.1"
    source = tmp_path / "settings.py"
    alias_expr = repr(aliases[0]) if len(aliases) == 1 else f"AliasChoices{aliases!r}"
    source.write_text(
        "from pydantic import AliasChoices, Field\n"
        "from pydantic_settings import BaseSettings, SettingsConfigDict\n"
        "class Settings(BaseSettings):\n"
        f"    model_config = SettingsConfigDict(case_sensitive=True, env_ignore_empty={ignore_empty})\n"
        f"    mode: str = Field('default', validation_alias={alias_expr})\n",
        encoding="utf-8",
    )
    # On Windows use the native wrapper. Other CI runners provide the same uppercase snapshot.
    runtime = {name if os.name == "nt" else name.upper(): value
               for name, value in declared.items() if value is not None}
    with patch.dict(os.environ, runtime, clear=True):
        assert runpy.run_path(str(source))["Settings"]().mode == expected

    scenario = write_declared_settings_scenario(tmp_path, platform="windows")
    metadata = tmp_path / "environment.json"

    def scan(values):
        metadata.write_text(json.dumps({"schema_version": "configwitness-environment/1", "bindings": [
            {"key": {"scope": "process", "owner": "settings.py", "name": name},
             "value": {"state": "missing"} if value is None else
             {"state": "known", "value": {"type": "string", "value": value}}}
            for name, value in values.items()
        ]}), encoding="utf-8")
        report = json.loads(subprocess.check_output([
            binary, "scan", tmp_path, "--scenario", scenario, "--format", "json", "--fail-on", "never",
        ], cwd=ROOT, timeout=10))
        field = next(item for item in report["values"] if item["key"]["scope"] == "app_settings")
        return field, [edge for edge in report["dependencies"] if edge["to"] == field["key"]]

    field, edges = scan(declared)
    assert field["value"] == {"state": "known", "value": {"type": "string", "value": expected}}
    assert [edge["from"]["name"] for edge in edges if edge["guard"] == "true_in_model"] == ([] if selected is None else [selected])
    if selected is not None:
        winner = next(candidate["definition"] for candidate in field["candidates"] if candidate["status"] == "selected")
        assert winner["source"]["path"] == "environment.json"
    if aliases == ("FEATURE_MODE",):
        collision, dependencies = scan({**declared, "FEATURE_MODE": "different"})
        assert collision["value"]["state"] == "unknown"
        assert not any(edge["guard"] == "true_in_model" for edge in dependencies)


@pytest.mark.parametrize("declaration,raw,error,supported", [
    ("int = Field(8080, ge=1, le=65535)", " +1_080 ", None, True),
    ("int = Field(8080, ge=1, le=65535)", "0", "greater_than_equal", True),
    ("int = Field(ge=1, le=65535)", "65536", "less_than_equal", True),
    ("int = Field(ge=1, le=65535)", "65535", None, True),
    ("int = 8080", "12.0", None, True),
    ("int = Field(8080, ge=1, le=65535)", " +1_080.000 ", None, True),
    ("int = Field(8080, ge=1, le=65535)", "0.00", "greater_than_equal", True),
    ("int = Field(8080, ge=1, le=65535)", "65536.0", "less_than_equal", True),
    ("int = 8080", "9223372036854775807.00", None, True),
    ("int = 8080", "-9223372036854775808.0", None, True),
    ("int = 8080", "9223372036854775808.0", None, False),
    ("int = 8080", "12.01", "int_parsing", False),
    ("int = 8080", "12.", "int_parsing", False),
    ("int = 8080", ".0", "int_parsing", False),
    ("int = 8080", "12 .0", "int_parsing", False),
    ("int = 8080", "12.０", "int_parsing", False),
    ("int = 8080", "1e2", "int_parsing", False),
    ("int = 8080", "0x10", "int_parsing", False),
    ("int = 8080", "25ms", "int_parsing", False),
    ("int = 8080", "", "int_parsing", False),
    ("int = 8080", "9223372036854775808", None, False),
    ("bool = False", "YES", None, True),
    ("bool = True", "0", None, True),
    ("bool = True", "Off", None, True),
    ("bool = False", "maybe", "bool_parsing", False),
    ("bool = False", "Yes ", "bool_parsing", False),
    ("int | None = Field(None, ge=1)", "12.00", None, True),
    ("int | None = Field(None, ge=1)", "0", "greater_than_equal", True),
    ("None | int = None", "27", None, True),
    ("int | None = None", None, None, True),
    ("bool | None = None", "Off", None, True),
    ("bool | None = None", "None", "bool_parsing", False),
    ("str | None = None", "", None, True),
    ("int | bool | None = None", "Off", None, False),
])
def test_pydantic_declared_typed_environment(binary, tmp_path, declaration, raw, error, supported):
    assert version("pydantic") == "2.11.7"
    assert version("pydantic-settings") == "2.10.1"
    source = tmp_path / "settings.py"
    source.write_text("from pydantic import Field\nfrom pydantic_settings import BaseSettings\n"
                      f"class Settings(BaseSettings):\n    sample: {declaration}\n", encoding="utf-8")
    kind = {"bool": bool, "str": str}.get(declaration.split()[0], int)
    env = {} if raw is None else {"SAMPLE": raw}
    with patch.dict(os.environ, env, clear=True):
        settings = runpy.run_path(str(source))["Settings"]
        if error:
            with pytest.raises(ValidationError) as failure:
                settings()
            assert [(item["loc"], item["type"]) for item in failure.value.errors()] == [(('sample',), error)]
            expected = TypeAdapter(kind).validate_python(raw) if supported else None
        else:
            expected = settings().sample
    scenario = write_declared_settings_scenario(tmp_path)
    metadata_value = {"state": "missing"} if raw is None else {
        "state": "known", "value": {"type": "string", "value": raw},
    }
    (tmp_path / "environment.json").write_text(json.dumps({
        "schema_version": "configwitness-environment/1", "bindings": [{
            "key": {"scope": "process", "owner": "settings.py", "name": "SAMPLE"},
            "value": metadata_value,
        }],
    }), encoding="utf-8")
    report = json.loads(subprocess.check_output([
        binary, "scan", tmp_path, "--scenario", scenario, "--format", "json", "--fail-on", "never",
    ], cwd=ROOT, timeout=10))
    field = next(item for item in report["values"] if item["key"]["scope"] == "app_settings"
                 and item["key"]["name"] == "sample")
    proven = [finding for finding in report["findings"] if finding["rule"] == "CW002"
              and finding["status"] == "proven_in_model"]
    if supported:
        expected_value = {"state": "null"} if expected is None else {"state": "known", "value": {
            "type": {bool: "boolean", int: "integer", str: "string"}[kind], "value": expected,
        }}
        assert field["value"] == expected_value
        selected = next(candidate["definition"] for candidate in field["candidates"]
                        if candidate["status"] == "selected")
        assert selected["source"]["path"] == ("settings.py" if raw is None else "environment.json")
        assert not any(issue["path"] == "settings.py" and issue["kind"] == "unsupported_source"
                       for issue in report["issues"])
        assert len(proven) == (1 if error else 0)
        if error:
            assert {span["path"] for span in proven[0]["sources"]} == {"settings.py", "environment.json"}
    else:
        assert field["value"]["state"] == "unknown"
        rejected = error == "bool_parsing" or raw in ("12 .0", "1e2", "0x10", "25ms", "")
        assert bool(proven) is rejected
        assert any(issue["path"] == "settings.py" and issue["kind"] == "unsupported_source"
                   for issue in report["issues"]) is not rejected
        if rejected:
            assert [item["rule_id"] for item in proven] == ["pydantic-declared-environment-format"]
            assert {span["path"] for span in proven[0]["sources"]} == {"settings.py", "environment.json"}


def test_cw008_declared_drift_preserves_redacted_uncertainty(binary):
    report = json.loads(subprocess.check_output(
        [binary, "coverage", "--root", WORKSPACE, "--compare-scenario", WORKSPACE / "scenario-testing.json",
         "--drift-policy", WORKSPACE / "drift-policy.json"], cwd=ROOT, timeout=10,
    ))
    comparison = report["scenario_comparison"]
    assert (comparison["base_scenario"], comparison["head_scenario"], comparison["declared_pairs"]) == (
        "workspace", "testing", 3,
    )
    findings = {item["rule_id"]: item for item in comparison["findings"]}
    assert set(findings) == {"service-port", "hidden-external"}
    assert all(item["rule"] == "CW008" for item in findings.values())
    assert findings["service-port"]["status"] == "proven_in_model"
    assert {source["path"] for source in findings["service-port"]["sources"]} == {
        "compose.yaml", "with-declared-env.yaml",
    }
    assert findings["hidden-external"]["status"] == "inconclusive"
    assert "workspace-env-metadata-canary" not in json.dumps(report)


@pytest.mark.parametrize(
    "observations,complete,count,gaps",
    [
        (None, False, None, ["pass", "fail", "skip"]),
        ([], True, 0, ["pass", "fail", "skip"]),
        ([("skip", "skipped"), ("outside", "passed")], False, 0, ["pass", "fail", "skip"]),
        ([("pass", "passed"), ("fail", "failed"), ("skip", "skipped")], True, 2, ["skip"]),
        ([("pass", "passed"), ("fail", "failed"), ("skip", "passed")], True, 3, []),
    ],
    ids=["no-observation", "certified-empty", "incomplete", "mixed-outcomes", "all-executed"],
)
def test_cw010_counts_observed_combinations(binary, tmp_path, observations, complete, count, gaps):
    source = {"path": "test_settings.py", "start_byte": 4, "end_byte": 23, "line": 2, "column": 3}
    rows = None if observations is None else [
        {"id": case, "outcome": outcome, "source": source if outcome == "skipped" else None}
        for case, outcome in observations
    ]
    evidence = tmp_path / "observations.json"
    evidence.write_text(json.dumps({
        "schema_version": "configwitness-coverage-evidence/1", "scenario_id": "workspace",
        "expected": ["pass", "fail", "skip"], "complete": complete, "observations": rows,
    }), encoding="utf-8")
    report = json.loads(subprocess.check_output(
        [binary, "coverage", "--root", WORKSPACE, "--observations", evidence], cwd=ROOT, timeout=10,
    ))
    observed = report["observations"]
    assert observed["expected_combinations"] == 3
    assert observed["executed_combinations"] == count
    assert report["observed_test_coverage"] == count
    assert observed["complete"] is complete
    assert [finding["rule_id"] for finding in observed["findings"]] == gaps
    for finding in observed["findings"]:
        assert finding["rule"] == "CW010"
        assert finding["status"] == ("proven_in_model" if complete else "inconclusive")
        if finding["rule_id"] == "skip" and observations and ("skip", "skipped") in observations:
            assert finding["sources"][0]["path"] == source["path"]
