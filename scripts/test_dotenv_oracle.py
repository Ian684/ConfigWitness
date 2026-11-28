"""Independent data checks against the pinned python-dotenv distribution."""
from importlib.metadata import version
from io import StringIO
import json
from pathlib import Path
import os

from dotenv import dotenv_values
import pytest

CASES = json.loads(
    (Path(__file__).resolve().parent.parent / "fixtures/semantics/python-dotenv.json")
    .read_text(encoding="utf-8")
)


@pytest.mark.parametrize("case", CASES, ids=[case["id"] for case in CASES])
def test_python_dotenv_reference(case, monkeypatch):
    assert version("python-dotenv") == "1.1.1"
    for key in tuple(os.environ):
        monkeypatch.delenv(key, raising=False)
    assert dotenv_values(stream=StringIO(case["input"])) == case["expected"]
