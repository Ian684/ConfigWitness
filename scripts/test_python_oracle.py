"""Trusted CPython observations for the static environment reader."""
import os
import sys

import pytest


@pytest.fixture(autouse=True)
def isolated_environment(monkeypatch):
    assert sys.version_info[:3] == (3, 12, 10)
    for key in ("CW_ORACLE_PORT", "CW_ORACLE_FLAG"):
        monkeypatch.delenv(key, raising=False)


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
