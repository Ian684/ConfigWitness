use configwitness_core::{
    CandidateStatus, ConfigValue, Definition, EvidenceKind, KeyId, PrecedenceRules, Scalar,
    ScopeKind, SourceSpan, UnknownReason, resolve_definitions,
};
use std::collections::{BTreeMap, BTreeSet};

fn known(text: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(text.to_owned()),
    }
}

fn definition(
    scope: ScopeKind,
    owner: &str,
    name: &str,
    rule: &str,
    file: &str,
    value: ConfigValue,
) -> Definition {
    Definition {
        key: KeyId {
            scope,
            owner: owner.into(),
            name: name.into(),
        },
        value,
        source: SourceSpan::new(file, 0, 5, 1, 1).unwrap(),
        precedence_rule: rule.into(),
        adapter_version: "fixture/1".into(),
        evidence: EvidenceKind::Observed,
    }
}

#[test]
fn precedence_is_scoped_and_explain_retains_overridden_rules_and_locations() {
    let rules = PrecedenceRules::from([(
        ScopeKind::ContainerRuntime,
        BTreeMap::from([("image".into(), 1), ("run".into(), 2)]),
    )]);
    let definitions = [
        definition(
            ScopeKind::ContainerRuntime,
            "api",
            "PORT",
            "run",
            "scenario.json",
            known(""),
        ),
        definition(
            ScopeKind::ContainerRuntime,
            "api",
            "PORT",
            "image",
            "Dockerfile",
            known("80"),
        ),
        definition(
            ScopeKind::HostInterpolation,
            "project",
            "PORT",
            "host",
            ".env.example",
            known("9000"),
        ),
        definition(
            ScopeKind::ContainerRuntime,
            "worker",
            "PORT",
            "image",
            "worker/Dockerfile",
            known("9001"),
        ),
    ];
    let resolved = resolve_definitions(&definitions, &rules, &BTreeSet::new()).unwrap();
    let api = resolved
        .iter()
        .find(|item| item.key.owner == "api")
        .unwrap();
    assert_eq!(api.value, known(""));
    assert_eq!(api.candidates.len(), 2);
    assert_eq!(api.candidates[0].status, CandidateStatus::Selected);
    assert_eq!(
        api.candidates[0].definition.source.path.as_str(),
        "scenario.json"
    );
    assert_eq!(api.candidates[1].status, CandidateStatus::Overridden);
    assert_eq!(api.candidates[1].definition.precedence_rule, "image");
    assert_eq!(
        resolved
            .iter()
            .find(|item| item.key.owner == "worker")
            .unwrap()
            .value,
        known("9001")
    );
    assert_eq!(
        resolved
            .iter()
            .find(|item| item.key.owner == "project")
            .unwrap()
            .value,
        known("9000")
    );
}

#[test]
fn equal_rank_disagreements_and_incomparable_sources_remain_explicit() {
    let scope = ScopeKind::Service;
    let a = definition(scope, "api", "VALUE", "a", "z.yaml", known("left"));
    let b = definition(scope, "api", "VALUE", "b", "a.yaml", known("right"));
    let ordered =
        PrecedenceRules::from([(scope, BTreeMap::from([("a".into(), 1), ("b".into(), 1)]))]);
    let tied = resolve_definitions(&[a.clone(), b.clone()], &ordered, &BTreeSet::new()).unwrap();
    assert!(
        matches!(&tied[0].value, ConfigValue::Conflict { definitions } if definitions.len() == 2)
    );
    assert!(
        tied[0]
            .candidates
            .iter()
            .all(|entry| entry.status == CandidateStatus::Contending)
    );
    let reversed =
        resolve_definitions(&[b.clone(), a.clone()], &ordered, &BTreeSet::new()).unwrap();
    assert_eq!(
        serde_json::to_value(&tied).unwrap(),
        serde_json::to_value(reversed).unwrap()
    );
    let unranked = resolve_definitions(&[a, b], &PrecedenceRules::new(), &BTreeSet::new()).unwrap();
    assert_eq!(
        unranked[0].value,
        ConfigValue::Unknown {
            reason: UnknownReason::Unavailable
        }
    );
    assert!(
        unranked[0]
            .candidates
            .iter()
            .all(|entry| entry.status == CandidateStatus::Contending)
    );
}

#[test]
fn secret_candidates_and_shadowed_plain_values_are_redacted_together() {
    let defs = [
        definition(
            ScopeKind::Project,
            "repo",
            "LABEL",
            "a",
            "a.env",
            ConfigValue::Redacted {},
        ),
        definition(
            ScopeKind::Project,
            "repo",
            "LABEL",
            "b",
            "b.env",
            known("private-resolver-canary"),
        ),
    ];
    let rules = PrecedenceRules::from([(
        ScopeKind::Project,
        BTreeMap::from([("a".into(), 1), ("b".into(), 2)]),
    )]);
    let combined = resolve_definitions(&defs, &rules, &BTreeSet::new()).unwrap();
    assert_eq!(combined[0].value, ConfigValue::Redacted {});
    assert!(
        combined[0]
            .candidates
            .iter()
            .all(|entry| entry.definition.value == ConfigValue::Redacted {})
    );
    assert!(
        !serde_json::to_string(&combined)
            .unwrap()
            .contains("private-resolver-canary")
    );
}
