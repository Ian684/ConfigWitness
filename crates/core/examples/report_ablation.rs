//! Compare scoped resolution and source attribution on deterministic models.

use configwitness_core::{
    CandidateStatus, Comparison, ConfigValue, Definition, DiagnosticStatus, EvidenceKind, KeyId,
    PrecedenceRules, Rule, RuleCode, RuleExpr, RuleValue, Scalar, ScopeKind, Severity, SourceSpan,
    evaluate_rules, resolve_definitions,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

struct Case {
    name: &'static str,
    definitions: Vec<Definition>,
    expected: Option<DiagnosticStatus>,
    flattened: Option<DiagnosticStatus>,
    selected: &'static [&'static str],
    contending: &'static [&'static str],
    overridden: &'static [&'static str],
}

#[derive(Serialize)]
struct Observation {
    case: &'static str,
    variant: &'static str,
    repetition: usize,
    status: Option<DiagnosticStatus>,
    expected_status: Option<DiagnosticStatus>,
    source_exact: bool,
    selected: Vec<String>,
    contending: Vec<String>,
    overridden: Vec<String>,
    elapsed_s: f64,
}

fn key(scope: ScopeKind) -> KeyId {
    KeyId {
        scope,
        owner: "configuration".into(),
        name: "PORT".into(),
    }
}

fn text(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.into()),
    }
}

fn definition(scope: ScopeKind, value: ConfigValue, priority: &str, path: &str) -> Definition {
    Definition {
        key: key(scope),
        value,
        source: SourceSpan::new(path, 0, 1, 1, 1).unwrap(),
        precedence_rule: priority.into(),
        adapter_version: "ablation/1".into(),
        evidence: EvidenceKind::Observed,
    }
}

fn cases() -> [Case; 6] {
    use DiagnosticStatus::{Inconclusive, ProvenInModel};
    use ScopeKind::{HostInterpolation, Service};

    let service = |value, level, path| definition(Service, value, level, path);
    let host = |value, level| definition(HostInterpolation, value, level, "host.json");
    [
        Case {
            name: "isolated-control",
            definitions: vec![service(text("8080"), "explicit", "service.json")],
            expected: None,
            flattened: None,
            selected: &["service.json"],
            contending: &[],
            overridden: &[],
        },
        Case {
            name: "equal-values",
            definitions: vec![
                host(text("8080"), "base"),
                service(text("8080"), "explicit", "service.json"),
            ],
            expected: None,
            flattened: None,
            selected: &["service.json"],
            contending: &[],
            overridden: &[],
        },
        Case {
            name: "collision-hides-defect",
            definitions: vec![
                host(text("8080"), "explicit"),
                service(text("9080"), "base", "defaults.json"),
            ],
            expected: Some(ProvenInModel),
            flattened: None,
            selected: &["defaults.json"],
            contending: &[],
            overridden: &[],
        },
        Case {
            name: "collision-reports-false-defect",
            definitions: vec![
                host(text("9080"), "explicit"),
                service(text("8080"), "base", "defaults.json"),
            ],
            expected: None,
            flattened: Some(ProvenInModel),
            selected: &["defaults.json"],
            contending: &[],
            overridden: &[],
        },
        Case {
            name: "ordered-override",
            definitions: vec![
                service(text("9080"), "base", "defaults.json"),
                service(text("8080"), "explicit", "service.json"),
            ],
            expected: None,
            flattened: None,
            selected: &["service.json"],
            contending: &[],
            overridden: &["defaults.json"],
        },
        Case {
            name: "equal-precedence-conflict",
            definitions: vec![
                service(text("9080"), "explicit", "alternate.json"),
                service(text("8080"), "explicit", "service.json"),
            ],
            expected: Some(Inconclusive),
            flattened: Some(Inconclusive),
            selected: &[],
            contending: &["alternate.json", "service.json"],
            overridden: &[],
        },
    ]
}

fn observe(
    case: &Case,
    variant: &'static str,
    repetition: usize,
    precedence: &PrecedenceRules,
) -> Observation {
    let flattened = variant == "no_scope";
    let scope = if flattened {
        ScopeKind::Project
    } else {
        ScopeKind::Service
    };
    let target = key(scope);
    let mut definitions = case.definitions.clone();
    if flattened {
        for definition in &mut definitions {
            definition.key.scope = scope;
        }
    }
    let rule = Rule {
        id: "service-port".into(),
        code: RuleCode::CW005,
        severity: Severity::Warning,
        when: None,
        requires: RuleExpr::Compare {
            operation: Comparison::Equal,
            left: RuleValue::Key {
                key: target.clone(),
            },
            right: RuleValue::Literal {
                value: Scalar::String("8080".into()),
            },
        },
        source: None,
    };
    let started = Instant::now();
    let resolved = resolve_definitions(&definitions, precedence, &BTreeSet::new()).unwrap();
    let values = resolved
        .iter()
        .map(|item| (item.key.clone(), item.value.clone()))
        .collect();
    let findings = evaluate_rules(&[rule], &values);
    let status = findings.first().map(|finding| finding.status);
    let resolution = resolved.iter().find(|item| item.key == target).unwrap();
    let paths = |status| -> Vec<String> {
        if variant == "no_provenance" {
            return Vec::new();
        }
        resolution
            .candidates
            .iter()
            .filter(|candidate| candidate.status == status)
            .map(|candidate| candidate.definition.source.path.as_str().to_owned())
            .collect()
    };
    let selected = paths(CandidateStatus::Selected);
    let contending = paths(CandidateStatus::Contending);
    let overridden = paths(CandidateStatus::Overridden);
    let elapsed_s = started.elapsed().as_secs_f64();
    Observation {
        case: case.name,
        variant,
        repetition,
        status,
        expected_status: if flattened {
            case.flattened
        } else {
            case.expected
        },
        source_exact: selected == case.selected
            && contending == case.contending
            && overridden == case.overridden,
        selected,
        contending,
        overridden,
        elapsed_s,
    }
}

fn main() {
    let precedence = [
        ScopeKind::Project,
        ScopeKind::HostInterpolation,
        ScopeKind::Service,
    ]
    .into_iter()
    .map(|scope| {
        (
            scope,
            BTreeMap::from([("base".into(), 1), ("explicit".into(), 2)]),
        )
    })
    .collect();
    let mut rows = Vec::new();
    for case in cases() {
        for repetition in 0..5 {
            let order = if repetition % 2 == 0 {
                ["full", "no_scope", "no_provenance"]
            } else {
                ["no_provenance", "no_scope", "full"]
            };
            rows.extend(order.map(|variant| observe(&case, variant, repetition, &precedence)));
        }
    }
    serde_json::to_writer(std::io::stdout().lock(), &rows).unwrap();
}
