use configwitness_core::{
    ComposeInterpolationError, ConfigValue, Scalar, UnknownReason, interpolate_compose,
};
use std::collections::BTreeMap;

fn string(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.to_owned()),
    }
}

#[test]
fn compose_interpolation_preserves_the_empty_unset_distinction() {
    let host = BTreeMap::from([
        ("EMPTY".into(), string("")),
        ("PORT".into(), string("8080")),
    ]);
    let checks = [
        ("${UNSET-fallback}", "fallback"),
        ("${UNSET:-fallback}", "fallback"),
        ("${EMPTY-fallback}", ""),
        ("${EMPTY:-fallback}", "fallback"),
        ("0.0.0.0:$PORT", "0.0.0.0:8080"),
        ("$PORT_2", ""),
        ("$$PORT", "$PORT"),
        ("$$${PORT}", "$8080"),
        ("${UNSET:-${PORT}}", "8080"),
        ("${PORT:+${PORT}}", "8080"),
        ("${EMPTY:+alt}", ""),
        ("${EMPTY+alt}", "alt"),
        ("literal $/ $", "literal $/ $"),
    ];
    for (input, expected) in checks {
        assert_eq!(
            interpolate_compose(input, &host, 100),
            Ok(string(expected)),
            "{input}"
        );
    }
}

#[test]
fn compose_errors_and_secret_taint_are_explicit() {
    let host = BTreeMap::from([
        ("SECRET".into(), ConfigValue::Redacted {}),
        ("EMPTY".into(), string("")),
    ]);
    assert_eq!(
        interpolate_compose("${EMPTY?message}", &host, 100),
        Ok(string(""))
    );
    assert_eq!(
        interpolate_compose("${EMPTY:?private-canary}", &host, 100),
        Err(ComposeInterpolationError::Required("EMPTY".into())),
    );
    assert_eq!(
        interpolate_compose("https://host/${SECRET}", &host, 100),
        Ok(ConfigValue::Redacted {}),
    );
    assert_eq!(
        interpolate_compose("${SECRET:-fallback}", &host, 100),
        Ok(ConfigValue::Redacted {}),
    );
    assert_eq!(
        interpolate_compose("${EMPTY", &host, 100),
        Err(ComposeInterpolationError::Syntax),
    );
    assert_eq!(
        interpolate_compose("12345", &host, 4),
        Err(ComposeInterpolationError::Limit),
    );
}

#[test]
fn unresolved_input_does_not_hide_an_invalid_or_required_suffix() {
    let host = BTreeMap::from([(
        "UNOBSERVED".into(),
        ConfigValue::Unknown {
            reason: UnknownReason::Unavailable,
        },
    )]);
    assert_eq!(
        interpolate_compose("${UNOBSERVED}${MALFORMED!", &host, 100),
        Err(ComposeInterpolationError::Syntax),
    );
    assert_eq!(
        interpolate_compose("${UNOBSERVED}${REQUIRED:?check}", &host, 100),
        Err(ComposeInterpolationError::Required("REQUIRED".into())),
    );
}
