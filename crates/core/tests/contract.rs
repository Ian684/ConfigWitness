use configwitness_core::{ConfigValue, Scalar, SourceSpan};

#[test]
fn synthetic_artifacts_validate_versions_limits_and_source_coordinates() {
    let scenario_wire = include_str!("../../../fixtures/demo/scenario.json");
    let scenario: configwitness_core::Scenario = serde_json::from_str(scenario_wire).unwrap();
    let cir_wire = include_str!("../../../fixtures/demo/cir.json");
    let cir: configwitness_core::Cir = serde_json::from_str(cir_wire).unwrap();
    assert_eq!(cir.scenario_id, scenario.id);
    assert_eq!(scenario.env_files[0].as_str(), ".env.example");
    assert!(
        serde_json::from_str::<configwitness_core::Scenario>(
            &scenario_wire.replace("configwitness-scenario/1", "configwitness-scenario/99")
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<configwitness_core::Scenario>(
            &scenario_wire.replace("\"depth\": 12", "\"depth\": 0")
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<configwitness_core::Cir>(
            &cir_wire.replace("configwitness-cir/1", "configwitness-cir/99")
        )
        .is_err()
    );
    let source = include_str!("../../../fixtures/demo/.env.example");
    let port = cir.definitions[0].source.bytes();
    let token = cir.definitions[1].source.bytes();
    assert_eq!(
        &source[port.start as usize..port.end as usize],
        "API_PORT=8080"
    );
    let (_, secret) = source[token.start as usize..token.end as usize]
        .split_once('=')
        .unwrap();
    assert_eq!(cir.definitions[1].value, ConfigValue::Redacted {});
    assert!(!format!("{cir:?}").contains(secret));
    assert!(!serde_json::to_string(&cir).unwrap().contains(secret));
    assert_eq!(
        serde_json::from_str::<configwitness_core::Cir>(&serde_json::to_string(&cir).unwrap())
            .unwrap(),
        cir
    );
}

#[test]
fn explicit_value_states_survive_wire_round_trip() {
    let values = [
        ConfigValue::Known {
            value: Scalar::String(String::new()),
        },
        ConfigValue::Missing {},
        ConfigValue::Null {},
        ConfigValue::Unknown {
            reason: configwitness_core::UnknownReason::Unsupported,
        },
        ConfigValue::Redacted {},
    ];
    let expected = [
        r#"{"state":"known","value":{"type":"string","value":""}}"#,
        r#"{"state":"missing"}"#,
        r#"{"state":"null"}"#,
        r#"{"state":"unknown","reason":"unsupported"}"#,
        r#"{"state":"redacted"}"#,
    ];
    for (value, wire) in values.iter().zip(expected) {
        assert_eq!(serde_json::to_string(value).unwrap(), wire);
        assert_eq!(&serde_json::from_str::<ConfigValue>(wire).unwrap(), value);
    }
    assert!(
        serde_json::from_str::<ConfigValue>(
            r#"{"state":"redacted","value":"unique-test-secret-7104"}"#
        )
        .is_err()
    );
}

#[test]
fn spans_reject_nonportable_paths_and_reversed_ranges() {
    for path in [
        "/home/a",
        "C:/secret",
        "../secret",
        "a/../secret",
        "a\\b",
        "a//b",
        "a/./b",
        "CON.txt",
        "a. ",
        "NUL",
    ] {
        assert!(SourceSpan::new(path, 0, 1, 1, 1).is_err(), "{path}");
    }
    assert!(SourceSpan::new("src/app.py", 2, 1, 1, 1).is_err());
    assert!(SourceSpan::new("src/app.py", 1, 2, 0, 1).is_err());
    let span = SourceSpan::new("src/app.py", 3, 9, 2, 2).unwrap();
    assert_eq!(span.path.as_str(), "src/app.py");
    let wire = serde_json::to_string(&span).unwrap();
    assert_eq!(serde_json::from_str::<SourceSpan>(&wire).unwrap(), span);
    assert!(serde_json::from_str::<SourceSpan>(&wire.replace("src/app.py", "../app.py")).is_err());
    assert!(
        serde_json::from_str::<SourceSpan>(&wire.replace("\"end_byte\":9", "\"end_byte\":1"))
            .is_err()
    );
}
