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
def test_cw002_default_matches_reference(tmp_path, declaration, config, expected_error, supported):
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

    executable = "configwitness.exe" if os.name == "nt" else "configwitness"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary = Path(os.environ.get("CW_TEST_BIN", target / "debug" / executable)).resolve(strict=True)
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
