"""Trusted CPython observations for the static environment reader."""
import json
import os
from pathlib import Path
import subprocess
import sys
import unicodedata

import pytest


ROOT = Path(__file__).resolve().parents[1]


@pytest.fixture(autouse=True)
def isolated_environment(monkeypatch):
    assert sys.version_info[:3] == (3, 12, 10)
    for key in ("CW_ORACLE_PORT", "CW_ORACLE_FLAG"):
        monkeypatch.delenv(key, raising=False)


def non_ascii_decimal_sequences():
    assert unicodedata.unidata_version == "15.0.0"
    for codepoint in range(128, sys.maxunicode + 1):
        if unicodedata.decimal(chr(codepoint), None) == 0:
            digits = "".join(chr(codepoint + offset) for offset in range(10))
            yield pytest.param(digits, True, id=f"Nd-U+{codepoint:04X}")


def test_missing_and_empty_read_paths(monkeypatch):
    assert os.getenv("CW_ORACLE_PORT", "8080") == "8080"
    assert os.environ.get("CW_ORACLE_PORT") is None
    with pytest.raises(KeyError):
        os.environ["CW_ORACLE_PORT"]
    monkeypatch.setenv("CW_ORACLE_PORT", "")
    assert os.getenv("CW_ORACLE_PORT", "8080") == ""
    assert os.environ["CW_ORACLE_PORT"] == ""


def test_python_string_truthiness_and_integer_conversion(monkeypatch):
    monkeypatch.setenv("CW_ORACLE_FLAG", "false")
    assert bool(os.getenv("CW_ORACLE_FLAG")) is True
    monkeypatch.setenv("CW_ORACLE_FLAG", "")
    assert bool(os.getenv("CW_ORACLE_FLAG")) is False
    monkeypatch.setenv("CW_ORACLE_PORT", "8080")
    assert int(os.environ["CW_ORACLE_PORT"]) == 8080
    monkeypatch.setenv("CW_ORACLE_PORT", "8x")
    with pytest.raises(ValueError):
        int(os.environ["CW_ORACLE_PORT"])


@pytest.mark.parametrize("settings_value,within_subset", [
    ("8080", True), ("+0012", True), ("  -12\t", True), ("\v-12\f", True),
    ("\u300012\u00a0", True), ("+1_024", True), ("-9_223_372_036_854_775_808", True),
    ("9_223_372_036_854_775_807", True), ("9223372036854775808", False),
    ("＋１２", True), ("+١_２\u0085", True), ("\u3000-𝟙٠\u00a0", True),
    ("²", True), ("Ⅷ", True), ("\U00010D40", True),
    pytest.param("0" * 4299 + "１", True, id="digit-limit-boundary"),
    pytest.param("0" * 4300 + "1", True, id="over-digit-limit"),
    ("", True), ("1__2", True), ("1_", True),
    ("+_1", True), ("1_ 2", True), ("\x1c12", True), ("0x10", True),
    *non_ascii_decimal_sequences(),
])
def test_declared_integer_cast_matches_cpython(settings_value, within_subset, tmp_path, monkeypatch):
    monkeypatch.setenv("CW_ORACLE_PORT", settings_value)
    prior_limit = sys.get_int_max_str_digits()
    try:
        sys.set_int_max_str_digits(sys.int_info.default_max_str_digits)
        number = int(os.environ["CW_ORACLE_PORT"])
    except ValueError:
        number = None
    finally:
        sys.set_int_max_str_digits(prior_limit)

    scenario = json.loads((ROOT / "fixtures/workspace/scenario-testing.json").read_bytes())
    scenario.update(id="python-oracle", compose_files=[], env_files=[], environment_ref="environment.json",
                    image_metadata_ref=None, versions={"python": "3.12.10"})
    scenario_path = tmp_path / "scenario.json"
    scenario_path.write_text(json.dumps(scenario), encoding="utf-8")
    (tmp_path / "environment.json").write_text(json.dumps({
        "schema_version": "configwitness-environment/1", "bindings": [{
            "key": {"scope": "process", "owner": "app.py", "name": "CW_ORACLE_PORT"},
            "value": {"state": "known", "value": {"type": "string", "value": settings_value}},
        }],
    }), encoding="utf-8")
    (tmp_path / "app.py").write_text('import os\nport = int(os.environ["CW_ORACLE_PORT"])\n', encoding="utf-8")
    executable = "configwitness.exe" if os.name == "nt" else "configwitness"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary = Path(os.environ.get("CW_TEST_BIN", target / "debug" / executable))
    result = json.loads(subprocess.check_output([
        binary, "scan", tmp_path, "--scenario", scenario_path, "--format", "json", "--fail-on", "never",
    ], timeout=10))
    cast = next(item for item in result["values"] if item["key"]["scope"] == "app_settings"
                and item["key"]["name"] == "CW_ORACLE_PORT")
    assert cast["candidates"][0]["definition"]["source"]["line"] == 2
    if within_subset and number is not None:
        assert cast["value"] == {"state": "known", "value": {"type": "integer", "value": number}}
    else:
        assert cast["value"]["state"] == "unknown"
