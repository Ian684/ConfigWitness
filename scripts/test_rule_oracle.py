"""Compare supported CW002 default checks with pinned Pydantic Settings."""
from importlib.metadata import version
import json
import os
from pathlib import Path
import runpy
import subprocess
from unittest.mock import patch

from pydantic import ValidationError
import pytest


ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "fixtures" / "workspace"


@pytest.fixture(scope="module")
def binary():
    executable = "configwitness.exe" if os.name == "nt" else "configwitness"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return Path(os.environ.get("CW_TEST_BIN", target / "debug" / executable)).resolve(strict=True)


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
    ],
    ids=[
        "below-lower-bound", "above-upper-bound", "inclusive-lower-bound",
        "inclusive-upper-bound", "upper-bound-only", "integer-to-string",
        "boolean-to-string", "string-default", "exclusive-bound-outside-subset",
        "disabled-validation-outside-subset",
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
            settings()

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
    if not supported:
        assert any(issue["kind"] == "unsupported_source" and issue["path"] == "settings.py"
                   for issue in report["issues"]), report["issues"]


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
