use configwitness_core::{ConfigValue, RelativePath, Scalar, parse_python_dotenv};
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Deserialize)]
struct Case {
    id: String,
    input: String,
    expected: BTreeMap<String, Option<String>>,
}

#[test]
fn python_dotenv_conformance() {
    let fixtures: Vec<Case> = serde_json::from_str(include_str!(
        "../../../fixtures/semantics/python-dotenv.json"
    ))
    .unwrap();
    for case in fixtures {
        let result = parse_python_dotenv(
            &case.input,
            &RelativePath::new(".env.example").unwrap(),
            &BTreeSet::new(),
            8192,
        )
        .unwrap();
        assert!(result.issues.is_empty(), "{}", case.id);
        let actual: BTreeMap<_, _> = result
            .bindings
            .into_iter()
            .map(|binding| {
                let value = match binding.value {
                    ConfigValue::Known {
                        value: Scalar::String(text),
                    } => Some(text),
                    ConfigValue::Null {} => None,
                    _ => panic!("unexpected state in {}", case.id),
                };
                (binding.key, value)
            })
            .collect();
        assert_eq!(actual, case.expected, "{}", case.id);
    }
}

#[test]
fn dotenv_reports_spans_and_keeps_secrets_out_of_public_data() {
    let input =
        "# 前置\r\n TOKEN=sensitive-test-canary\r\nDERIVED=before${TOKEN}\r\nA=one\r\nA=two";
    let output = parse_python_dotenv(
        input,
        &RelativePath::new(".env.example").unwrap(),
        &BTreeSet::new(),
        8192,
    )
    .unwrap();
    assert!(output.issues.is_empty());
    assert_eq!(output.bindings[0].value, ConfigValue::Redacted {});
    assert_eq!(output.bindings[1].value, ConfigValue::Redacted {});
    assert_eq!(output.bindings[0].source.line_column(), (2, 2));
    for binding in &output.bindings {
        let bytes = binding.source.bytes();
        assert!(input[bytes.start as usize..bytes.end as usize].starts_with(&binding.key));
    }
    assert_eq!(output.bindings[2].key, output.bindings[3].key);
    assert!(!format!("{output:?}").contains("sensitive-test-canary"));
    assert!(
        !serde_json::to_string(&output)
            .unwrap()
            .contains("sensitive-test-canary")
    );
}

#[test]
fn dotenv_bounds_input_and_reports_malformed_lines() {
    let path = RelativePath::new(".env.example").unwrap();
    let malformed = "A='broken\n";
    assert!(parse_python_dotenv(malformed, &path, &BTreeSet::new(), 4).is_err());
    let output = parse_python_dotenv(malformed, &path, &BTreeSet::new(), 2048).unwrap();
    assert!(output.bindings.is_empty());
    assert_eq!(output.issues.len(), 1);
    assert_eq!(output.issues[0].line_column(), (1, 1));
}
