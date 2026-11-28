use configwitness_core::{
    ConfigValue, DiagnosticStatus, KeyId, RuleBook, RuleError, Scalar, ScopeKind, UnknownReason,
    evaluate_rules,
};
use std::collections::BTreeMap;

const CONTRACT: &str = r#"{
  "schema_version":"configwitness-rules/1",
  "rules":[{
    "id":"cache-dependency",
    "code":"CW006",
    "severity":"error",
    "when":{"op":"compare","operation":"equal",
      "left":{"kind":"key","key":{"scope":"service","owner":"api","name":"CACHE"}},
      "right":{"kind":"literal","value":{"type":"boolean","value":true}}},
    "requires":{"op":"range","value":{"kind":"key","key":{"scope":"service","owner":"redis","name":"PORT"}},
      "minimum":1,"maximum":65535}
  }]
}"#;

fn key(owner: &str, name: &str) -> KeyId {
    KeyId {
        scope: ScopeKind::Service,
        owner: owner.into(),
        name: name.into(),
    }
}

#[test]
fn typed_rule_guards_distinguish_failure_success_and_unseen_inputs() {
    let book = RuleBook::parse_json(CONTRACT.as_bytes()).unwrap();
    let cache = key("api", "CACHE");
    let port = key("redis", "PORT");
    let mut values = BTreeMap::new();
    values.insert(
        cache.clone(),
        ConfigValue::Known {
            value: Scalar::Boolean(true),
        },
    );
    assert_eq!(
        evaluate_rules(&book.rules, &values)[0].status,
        DiagnosticStatus::Inconclusive
    );
    values.insert(
        port.clone(),
        ConfigValue::Known {
            value: Scalar::Integer(0),
        },
    );
    assert_eq!(
        evaluate_rules(&book.rules, &values)[0].status,
        DiagnosticStatus::ProvenInModel
    );
    values.insert(
        port,
        ConfigValue::Known {
            value: Scalar::Integer(6379),
        },
    );
    assert!(evaluate_rules(&book.rules, &values).is_empty());
    values.insert(
        cache.clone(),
        ConfigValue::Unknown {
            reason: UnknownReason::Unavailable,
        },
    );
    assert!(evaluate_rules(&book.rules, &values).is_empty());
    values.insert(
        cache,
        ConfigValue::Known {
            value: Scalar::Boolean(false),
        },
    );
    values.remove(&key("redis", "PORT"));
    assert!(evaluate_rules(&book.rules, &values).is_empty());
}

#[test]
fn rule_compile_rejects_ill_typed_ranges_and_unknown_syntax() {
    let bad_range = CONTRACT.replace("\"minimum\":1", "\"minimum\":65536");
    assert_eq!(
        RuleBook::parse_json(bad_range.as_bytes()).unwrap_err(),
        RuleError::Type
    );
    let bad_op = CONTRACT.replace("\"op\":\"range\"", "\"op\":\"execute\"");
    assert_eq!(
        RuleBook::parse_json(bad_op.as_bytes()).unwrap_err(),
        RuleError::Format
    );
    let mut large = CONTRACT.to_owned();
    large.extend(std::iter::repeat_n(' ', 131072));
    assert_eq!(
        RuleBook::parse_json(large.as_bytes()).unwrap_err(),
        RuleError::Limit
    );
}
