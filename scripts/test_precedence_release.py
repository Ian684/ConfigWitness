"""Frozen CW003 release set 1. Reuses the pinned Compose reference helpers."""
import json

import pytest

from test_compose_oracle import ROOT, compose, scan_compose_fixture  # noqa: F401

CASES = json.loads((ROOT / "benchmarks/fixtures/precedence-release-1.json").read_bytes())["cases"]


@pytest.mark.parametrize("case", CASES, ids=lambda case: case["id"])
def test_cw003_release_1_precedence_sources(compose, tmp_path, case):  # noqa: F811
    layers = [{"services": {"api": {"image": "synthetic:test", **layer}}} for layer in case["layers"]]
    host = {key: value for key, value in case["host"].items() if value is not None}
    rendered = compose(layers, variables=host, env_files=case["files"])
    assert rendered.returncode == 0, rendered.stderr
    oracle = json.loads(rendered.stdout)["services"]["api"]["environment"]["MODE"]
    assert oracle == case["selected"], "Compose disagrees with the frozen selected value"
    declared_files = dict.fromkeys(
        entry if isinstance(entry, str) else entry["path"]
        for layer in case["layers"] for entry in layer.get("env_file", [])
    )
    report = scan_compose_fixture(tmp_path, files=len(layers), env_files=declared_files, host_values=case["host"])
    key = {"scope": "service", "owner": "api", "name": "MODE"}
    selected = next(item["value"] for item in report["values"] if item["key"] == key)
    findings = [item for item in report["findings"] if item["rule"] == "CW003" and item["keys"] == [key]]
    spans = [source for finding in findings for source in finding["sources"]]
    assert selected == {"state": "known", "value": {"type": "string", "value": oracle}}
    assert [item["status"] for item in findings] == (["candidate"] if case["sources"] else [])
    assert sorted({source["path"] for source in spans}) == sorted(case["sources"])
    for source in spans:
        data = (tmp_path / source["path"]).read_bytes()
        start, end = source["start_byte"], source["end_byte"]
        assert 0 <= start < end <= len(data)
        assert data.count(b"\n", 0, start) + 1 == source["line"]
