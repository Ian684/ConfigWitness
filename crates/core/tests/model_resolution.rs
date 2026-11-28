use configwitness_core::{
    CandidateStatus, ConfigValue, Definition, EvidenceKind, Expression, KeyId, ModelDefinition,
    PrecedenceRules, Predicate, Scalar, ScopeKind, SourceSpan, UnknownReason, resolve_model,
};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn incremental_resolution_matches_full_rebuild_after_edits_removal_and_new_cycles() {
    use configwitness_core::IncrementalResolver;
    let a = record("A", "base", string("before"));
    let mut b = record("B", "base", ConfigValue::Missing {});
    b.expression = Some(Expression::Ref(key("A")));
    let c = record("C", "base", string("independent"));
    let rules = PrecedenceRules::new();
    let sensitive = BTreeSet::new();
    let mut index = IncrementalResolver::new(
        vec![a.clone(), b.clone(), c.clone()],
        rules.clone(),
        sensitive.clone(),
        100,
    )
    .unwrap();
    let mut updated_a = a;
    updated_a.definition.value = string("after");
    let changed = vec![updated_a.clone(), b.clone(), c.clone()];
    let stats = index.update(changed.clone()).unwrap();
    assert_eq!(stats.evaluated_keys, 2);
    assert!(!stats.full_rebuild);
    let expected = resolve_model(&changed, &rules, &sensitive, 100).unwrap();
    assert_eq!(
        serde_json::to_value(index.result()).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    let reordered = vec![c.clone(), b.clone(), updated_a.clone()];
    let stats = index.update(reordered).unwrap();
    assert_eq!(stats.evaluated_keys, 0);
    assert_eq!(
        serde_json::to_value(index.result()).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
    let removed = vec![b.clone(), c.clone()];
    let stats = index.update(removed.clone()).unwrap();
    assert_eq!(stats.evaluated_keys, 1);
    let expected = resolve_model(&removed, &rules, &sensitive, 100).unwrap();
    assert_eq!(
        serde_json::to_value(index.result()).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
    updated_a.expression = Some(Expression::Ref(key("B")));
    let cyclic = vec![updated_a, b, c];
    let stats = index.update(cyclic.clone()).unwrap();
    assert!(stats.full_rebuild);
    let expected = resolve_model(&cyclic, &rules, &sensitive, 100).unwrap();
    assert_eq!(
        serde_json::to_value(index.result()).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
}

#[test]
fn incremental_resolution_rechecks_the_budget_when_the_graph_is_unchanged() {
    use configwitness_core::IncrementalResolver;
    let a = record("A", "base", string("input"));
    let mut b = record("B", "base", ConfigValue::Missing {});
    b.expression = Some(Expression::Ref(key("A")));
    let rules = PrecedenceRules::new();
    let sensitive = BTreeSet::new();
    let budget = 3;
    let mut index = IncrementalResolver::new(
        vec![a.clone(), b.clone()],
        rules.clone(),
        sensitive.clone(),
        budget,
    )
    .unwrap();
    assert!(!index.result().exhausted);
    b.expression = Some(Expression::Concat(vec![
        Expression::Ref(key("A")),
        Expression::Literal(string("suffix")),
    ]));
    let changed = vec![a, b];
    let stats = index.update(changed.clone()).unwrap();
    assert!(stats.full_rebuild && index.result().exhausted);
    let expected = resolve_model(&changed, &rules, &sensitive, budget).unwrap();
    assert_eq!(
        serde_json::to_vec(index.result()).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
}

fn key(name: &str) -> KeyId {
    KeyId {
        scope: ScopeKind::Service,
        owner: "api".into(),
        name: name.into(),
    }
}

fn string(text: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(text.into()),
    }
}

fn record(name: &str, rank: &str, value: ConfigValue) -> ModelDefinition {
    ModelDefinition {
        definition: Definition {
            key: key(name),
            value,
            source: SourceSpan::new("scenario.json", 0, 1, 1, 1).unwrap(),
            precedence_rule: rank.into(),
            adapter_version: "fixture/1".into(),
            evidence: EvidenceKind::Observed,
        },
        expression: None,
        guard: None,
    }
}

#[test]
fn worklist_resolves_transitive_guards_and_keeps_inactive_candidates() {
    let mut guarded = record("A_PORT", "override", string("9000"));
    guarded.guard = Some(Predicate::Truthy(Expression::Ref(key("Z_FLAG"))));
    let mut consumer = record("B_URL", "base", ConfigValue::Missing {});
    consumer.expression = Some(Expression::Concat(vec![
        Expression::Literal(string("http://localhost:")),
        Expression::Ref(key("A_PORT")),
    ]));
    let rules = PrecedenceRules::from([(
        ScopeKind::Service,
        BTreeMap::from([("base".into(), 1), ("override".into(), 2)]),
    )]);
    let mut definitions = vec![
        guarded,
        consumer,
        record("A_PORT", "base", string("8080")),
        record(
            "Z_FLAG",
            "base",
            ConfigValue::Known {
                value: Scalar::Boolean(false),
            },
        ),
    ];
    let result = resolve_model(&definitions, &rules, &BTreeSet::new(), 40).unwrap();
    assert_eq!(
        result.value(&key("B_URL")),
        &string("http://localhost:8080")
    );
    assert!(
        result.values[0]
            .candidates
            .iter()
            .any(|entry| entry.status == CandidateStatus::Inactive)
    );
    definitions[3].definition.value = string("false");
    let changed = resolve_model(&definitions, &rules, &BTreeSet::new(), 40).unwrap();
    assert_eq!(
        changed.value(&key("B_URL")),
        &string("http://localhost:9000")
    );
    assert!(!changed.exhausted);
}

#[test]
fn unresolved_cycles_and_work_budgets_do_not_become_missing_or_default() {
    let mut a = record("A", "base", ConfigValue::Missing {});
    let mut b = record("B", "base", ConfigValue::Missing {});
    a.expression = Some(Expression::Default {
        value: Box::new(Expression::Ref(key("B"))),
        fallback: Box::new(Expression::Literal(string("fallback"))),
        on_empty: true,
    });
    b.expression = Some(Expression::Ref(key("A")));
    let known = record("C", "base", string("independent"));
    let result = resolve_model(
        &[a.clone(), b.clone(), known.clone()],
        &PrecedenceRules::new(),
        &BTreeSet::new(),
        20,
    )
    .unwrap();
    assert_eq!(
        result.value(&key("A")),
        &ConfigValue::Unknown {
            reason: UnknownReason::Cycle
        }
    );
    assert_eq!(
        result.value(&key("B")),
        &ConfigValue::Unknown {
            reason: UnknownReason::Cycle
        }
    );
    assert_eq!(result.value(&key("C")), &string("independent"));
    assert!(!result.exhausted);
    let bounded =
        resolve_model(&[a, b, known], &PrecedenceRules::new(), &BTreeSet::new(), 1).unwrap();
    assert!(bounded.exhausted);
    assert_eq!(
        bounded.value(&key("B")),
        &ConfigValue::Unknown {
            reason: UnknownReason::Limit
        }
    );
}
