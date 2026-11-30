"""CW010 from a real pytest JUnit report, checked against an independent XML reading."""
import json
import os
from pathlib import Path
import subprocess
import sys
import xml.etree.ElementTree as ElementTree

import pytest

from test_compose_oracle import workspace_binary

MODULE = '''import pytest


@pytest.fixture
def broken():
    raise RuntimeError("synthetic setup error")


def test_pass():
    assert True


def test_fail():
    assert False


def test_error(broken):
    pass


def test_skip():
    pytest.skip("synthetic precondition")


@pytest.mark.xfail(reason="synthetic expected failure")
def test_xfail():
    assert False
'''
PARAMETRIZED = '''

@pytest.mark.parametrize("value", [1])
def test_param(value):
    assert value
'''
EXPECTED = [f"test_app.{name}" for name in ("test_pass", "test_fail", "test_error", "test_skip",
                                            "test_xfail", "test_missing")]


def run_pytest(directory, module):
    (directory / "test_app.py").write_text(module, encoding="ascii")
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR", "PYTHONPATH") if key in os.environ}
    result = subprocess.run([sys.executable, "-m", "pytest", "-q", "-p", "no:cacheprovider",
                             "--junitxml=reports/junit.xml", "test_app.py"], cwd=directory, env=env,
                            capture_output=True, timeout=60)
    assert result.returncode == 1, result.stdout.decode()
    return directory / "reports/junit.xml"


def independent(report):
    observed = {}
    for case in ElementTree.parse(report).iter("testcase"):
        identifier = f"{case.get('classname')}.{case.get('name')}"
        children = {child.tag: child for child in case}
        if "failure" in children or "error" in children:
            observed[identifier] = "executed"
        elif "skipped" in children:
            xfail = children["skipped"].get("type") == "pytest.xfail"
            observed[identifier] = "unknown" if xfail else "skipped"
        else:
            observed[identifier] = "executed"
    return observed


@pytest.mark.parametrize("parametrized", [False, True])
def test_cw010_reads_a_pytest_junit_report(tmp_path, parametrized):
    report = run_pytest(tmp_path, MODULE + (PARAMETRIZED if parametrized else ""))
    observed = independent(report)
    assert observed.get("test_app.test_xfail") == "unknown"
    assert observed.get("test_app.test_skip") == "skipped"
    plan = {"schema_version": "configwitness-coverage-evidence/1", "scenario_id": "workspace",
            "expected": EXPECTED, "complete": True}
    (tmp_path / "plan.json").write_text(json.dumps(plan), encoding="ascii")
    scanned = subprocess.run([workspace_binary(), "coverage", "--root", ".", "--observations", "plan.json",
                              "--junit", "reports/junit.xml"], cwd=tmp_path, capture_output=True, timeout=20)
    assert scanned.returncode == 0, scanned.stderr
    check = json.loads(scanned.stdout)["observations"]
    unmapped = sum("[" in name for name in observed)
    assert check["junit"]["unmapped"] == unmapped == int(parametrized)
    assert check["complete"] is not parametrized
    executed = [name for name in EXPECTED if observed.get(name) == "executed"]
    assert check["executed_combinations"] == len(executed) == 3
    gaps = {}
    for finding in check["findings"]:
        assert finding["rule"] == "CW010"
        gaps[finding["rule_id"]] = finding["status"]
    expected_gaps = {name: ("inconclusive" if parametrized or observed.get(name) == "unknown" else "proven_in_model")
                     for name in EXPECTED if observed.get(name) != "executed"}
    assert gaps == expected_gaps
    data = report.read_bytes()
    for finding in check["findings"]:
        for span in finding["sources"]:
            assert span["path"] == "reports/junit.xml"
            text = data[span["start_byte"]:span["end_byte"]].decode("utf-8")
            assert text.startswith("<testcase") and finding["rule_id"].split(".")[-1] in text
