"""Independent Pydantic Settings observations for the initial adapter scope."""
from importlib.metadata import version
import os

from pydantic import AliasChoices, BaseModel, Field, ValidationError
from pydantic_settings import BaseSettings, SettingsConfigDict
import pytest


@pytest.fixture(autouse=True)
def clean_fixture_environment(monkeypatch):
    assert version("pydantic") == "2.11.7"
    assert version("pydantic-settings") == "2.10.1"
    for key in tuple(os.environ):
        monkeypatch.delenv(key, raising=False)


def test_explicit_initializer_env_dotenv_and_default(monkeypatch, tmp_path):
    class Settings(BaseSettings):
        model_config = SettingsConfigDict(env_prefix="CW_")
        port: int = 8080

    dotenv = tmp_path / "fixture.env"
    dotenv.write_text("CW_PORT=8081\n", encoding="utf-8")
    assert Settings().port == 8080
    assert Settings(_env_file=dotenv).port == 8081
    monkeypatch.setenv("CW_PORT", "8082")
    assert Settings(_env_file=dotenv).port == 8082
    assert Settings(port=8083, _env_file=dotenv).port == 8083


def test_validation_alias_choices_and_prefix(monkeypatch):
    class Settings(BaseSettings):
        model_config = SettingsConfigDict(env_prefix="CW_")
        flavor: str = Field(validation_alias=AliasChoices("NEW_FLAVOR", "OLD_FLAVOR"))

    monkeypatch.setenv("CW_NEW_FLAVOR", "prefix-is-not-used")
    with pytest.raises(ValidationError, match="Field required"):
        Settings()
    monkeypatch.setenv("OLD_FLAVOR", "old")
    assert Settings().flavor == "old"
    monkeypatch.setenv("NEW_FLAVOR", "new")
    assert Settings().flavor == "new"


def test_nested_delimiter_overrides_json_member(monkeypatch):
    class Inner(BaseModel):
        timeout: int
        region: str

    class Settings(BaseSettings):
        model_config = SettingsConfigDict(env_nested_delimiter="__")
        conn: Inner

    monkeypatch.setenv("CONN", '{"timeout":15,"region":"synthetic"}')
    monkeypatch.setenv("CONN__TIMEOUT", "30")
    assert Settings().conn.model_dump() == {"timeout": 30, "region": "synthetic"}


def test_integer_constraint_failure(monkeypatch):
    class Settings(BaseSettings):
        port: int = Field(ge=1, le=65535)

    monkeypatch.setenv("PORT", "65536")
    with pytest.raises(ValidationError) as error:
        Settings()
    assert error.value.errors()[0]["type"] == "less_than_equal"


def test_empty_value_is_input_unless_ignored(monkeypatch):
    class Settings(BaseSettings):
        value: str = "default"

    class IgnoreEmpty(Settings):
        model_config = SettingsConfigDict(env_ignore_empty=True)

    monkeypatch.setenv("VALUE", "")
    assert Settings().value == ""
    assert IgnoreEmpty().value == "default"
