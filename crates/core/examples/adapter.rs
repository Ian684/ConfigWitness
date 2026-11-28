use configwitness_core::{
    Definition, EvidenceKind, KeyId, PrecedenceRules, RelativePath, Scalar, ScopeKind,
    StructuralFormat, parse_structure, resolve_definitions,
};
use std::collections::{BTreeMap, BTreeSet};

// An example adapter with a declared boolean field in a fixed synthetic document.
fn main() -> Result<(), &'static str> {
    const INPUT: &str = r#"{"cache_enabled":true}"#;
    let path = RelativePath::new("service.json")?;
    let parsed = parse_structure(StructuralFormat::Json, INPUT, &path, 4096)
        .map_err(|_| "Unsupported JSON")?;
    let source = parsed
        .nodes
        .iter()
        .find(|node| !node.path.is_empty())
        .and_then(|node| node.source.clone())
        .ok_or("No boolean field span")?;
    let key = KeyId {
        scope: ScopeKind::Service,
        owner: "api".to_owned(),
        name: "cache_enabled".to_owned(),
    };
    // The example reads values with its declared schema; it retains the shared parser's span.
    let document: serde_json::Value =
        serde_json::from_str(INPUT).map_err(|_| "Unsupported JSON")?;
    let value = document["cache_enabled"].as_bool().ok_or("Not a boolean")?;
    let definition = Definition {
        key,
        value: configwitness_core::ConfigValue::Known {
            value: Scalar::Boolean(value),
        },
        source,
        precedence_rule: "example-json/explicit".to_owned(),
        adapter_version: "example-json/1".to_owned(),
        evidence: EvidenceKind::Observed,
    };
    let rules: PrecedenceRules = BTreeMap::from([(
        ScopeKind::Service,
        BTreeMap::from([("example-json/explicit".to_owned(), 1)]),
    )]);
    let result = resolve_definitions(&[definition], &rules, &BTreeSet::new())
        .map_err(|_| "Resolver limit")?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|_| "Cannot write JSON")?
    );
    Ok(())
}
