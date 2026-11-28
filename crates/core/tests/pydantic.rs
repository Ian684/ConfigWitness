use configwitness_core::{ConfigValue, RelativePath, Scalar, parse_python_env};

#[test]
fn pydantic_records_ordered_alias_choices_and_empty_env_policy() {
    let path = RelativePath::new("settings.py").unwrap();
    let src = concat!(
        "from pydantic_settings import BaseSettings, SettingsConfigDict\n",
        "from pydantic import Field, AliasChoices as Choices\n",
        "class Settings(BaseSettings):\n",
        "    model_config = SettingsConfigDict(env_prefix='CW_', env_ignore_empty=True)\n",
        "    flavor: str = Field(alias='declaration', validation_alias=Choices('NEW_FLAVOR', 'OLD_FLAVOR'))\n",
        "    opaque: str = Field(validation_alias=Choices('ONE', expression()))\n",
    );
    let parsed = parse_python_env(src, &path, 4096).unwrap();
    let settings = &parsed.settings[0];
    assert_eq!(settings.env_ignore_empty, Some(true));
    assert_eq!(
        settings.fields[0].environment_names,
        ["NEW_FLAVOR", "OLD_FLAVOR"]
    );
    assert!(settings.fields[1].environment_names.is_empty());
    assert_eq!(settings.coverage_gaps.len(), 1);
}

#[test]
fn pydantic_static_fields_preserve_prefix_alias_constraints_and_redaction() {
    let path = RelativePath::new("settings.py").unwrap();
    let src = concat!(
        "from pydantic_settings import BaseSettings as BS, SettingsConfigDict as Cfg\n",
        "from pydantic import Field\n",
        "class Settings(BS):\n",
        "    model_config = Cfg(env_prefix='APP_', env_nested_delimiter='__', case_sensitive=True)\n",
        "    port: int = Field(8080, ge=1, le=65535)\n",
        "    zone: str = Field(validation_alias='REGION')\n",
        "    token: str = 'synthetic-field-canary'\n",
        "    flag: bool = False\n",
    );
    let result = parse_python_env(src, &path, 4096).unwrap();
    let settings = &result.settings[0];
    assert!(settings.coverage_gaps.is_empty());
    assert_eq!(settings.class_name, "Settings");
    assert_eq!(settings.env_prefix.as_deref(), Some("APP_"));
    assert_eq!(settings.env_nested_delimiter.as_deref(), Some("__"));
    assert_eq!(settings.case_sensitive, Some(true));
    assert_eq!(
        settings.fields[0].environment_name.as_deref(),
        Some("APP_port")
    );
    assert_eq!(settings.fields[0].integer_minimum, Some(1));
    assert_eq!(settings.fields[0].integer_maximum, Some(65535));
    assert_eq!(
        settings.fields[1].environment_name.as_deref(),
        Some("REGION")
    );
    assert_eq!(settings.fields[1].default, ConfigValue::Missing {});
    assert_eq!(settings.fields[2].default, ConfigValue::Redacted {});
    assert_eq!(
        settings.fields[3].default,
        ConfigValue::Known {
            value: Scalar::Boolean(false)
        }
    );
    assert!(
        !serde_json::to_string(&result)
            .unwrap()
            .contains("synthetic-field-canary")
    );
}

#[test]
fn custom_sources_and_dynamic_configuration_have_explicit_gaps() {
    let path = RelativePath::new("settings.py").unwrap();
    let src = concat!(
        "from pydantic_settings import BaseSettings, SettingsConfigDict\n",
        "class Settings(BaseSettings):\n",
        "    model_config = SettingsConfigDict(env_prefix=choose_prefix())\n",
        "    port: int\n",
        "    def settings_customise_sources(cls, init_settings):\n",
        "        return ()\n",
    );
    let result = parse_python_env(src, &path, 4096).unwrap();
    let settings = &result.settings[0];
    assert_eq!(settings.fields[0].environment_name, None);
    assert_eq!(settings.coverage_gaps.len(), 2);
}
