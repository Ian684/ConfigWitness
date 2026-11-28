use configwitness_core::{ConfigValue, RelativePath, Scalar, UnknownReason, parse_compose_dotenv};
use std::collections::{BTreeMap, BTreeSet};

fn string(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.to_owned()),
    }
}

#[test]
fn compose_dotenv_matches_the_pinned_fixture() {
    let path = RelativePath::new("compose-dotenv.env").unwrap();
    let input = include_str!("../../../fixtures/semantics/compose-dotenv.env");
    let host = BTreeMap::from([
        ("LOCAL".into(), string("host")),
        ("INHERITED".into(), string("external")),
    ]);
    let document = parse_compose_dotenv(input, &path, &host, &BTreeSet::new(), 4096).unwrap();
    assert!(document.issues.is_empty());
    let values: BTreeMap<_, _> = document
        .bindings
        .into_iter()
        .filter(|binding| binding.value != (ConfigValue::Missing {}))
        .map(|binding| (binding.key, binding.value))
        .collect();
    let expected = BTreeMap::from([
        ("LOCAL".into(), string("local")),
        ("REFERENCE".into(), string("host")),
        ("LITERAL".into(), string("${LOCAL}")),
        ("COLON".into(), string("value")),
        ("EMPTY".into(), string("")),
        ("FALLBACK".into(), string("default")),
        ("ESCAPED".into(), string("$LOCAL")),
        ("INHERITED".into(), string("external")),
        ("DUPLICATE".into(), string("second")),
    ]);
    assert_eq!(values, expected);
}

#[test]
fn compose_dotenv_distinguishes_required_failure_and_secret_derivation() {
    let path = RelativePath::new(".env.example").unwrap();
    let input = "\u{feff}API_TOKEN=unique-compose-canary\r\nDERIVED=\"path/$API_TOKEN\"\r\nPORT=${REQUIRED:?private-message}";
    let document =
        parse_compose_dotenv(input, &path, &BTreeMap::new(), &BTreeSet::new(), 4096).unwrap();
    assert_eq!(document.bindings[0].source.bytes().start, 3);
    assert_eq!(document.bindings[1].value, ConfigValue::Redacted {});
    assert_eq!(
        document.bindings[2].value,
        ConfigValue::Unknown {
            reason: UnknownReason::Unavailable
        }
    );
    assert_eq!(document.issues.len(), 1);
    assert!(!format!("{document:?}").contains("unique-compose-canary"));
    assert!(!format!("{document:?}").contains("private-message"));
}
