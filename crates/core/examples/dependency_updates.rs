//! Time core resolution after a single low- or high-fanout edit.

use configwitness_core::{
    ConfigValue, Definition, EvidenceKind, Expression, IncrementalResolver, KeyId, ModelDefinition,
    ModelResolution, PrecedenceRules, Scalar, ScopeKind, SourceSpan, UpdateStats, resolve_model,
};
use serde::Serialize;
use std::{collections::BTreeSet, env, time::Instant};

const MAX_WORK: usize = 1_000_000;

#[derive(Serialize)]
struct ResultRow {
    keys: usize,
    references: usize,
    edit: &'static str,
    repetition: usize,
    links: usize,
    evaluated_keys: usize,
    expected_evaluated_keys: usize,
    full_rebuild: bool,
    incremental_seconds: f64,
    full_seconds: f64,
}

fn key(name: String) -> KeyId {
    KeyId {
        scope: ScopeKind::Project,
        owner: "benchmark".into(),
        name,
    }
}

fn text(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.into()),
    }
}

fn record(key: KeyId, value: ConfigValue, expression: Option<Expression>) -> ModelDefinition {
    ModelDefinition {
        definition: Definition {
            key,
            value,
            source: SourceSpan::new("synthetic.json", 0, 1, 1, 1).unwrap(),
            precedence_rule: "fixture".into(),
            adapter_version: "fixture/1".into(),
            evidence: EvidenceKind::Observed,
        },
        expression,
        guard: None,
    }
}

fn fixture(keys: usize, references: usize) -> Vec<ModelDefinition> {
    let hosts = keys / 3;
    let roots: Vec<_> = (0..hosts)
        .map(|index| key(format!("H{index:05}")))
        .collect();
    let mut definitions: Vec<_> = roots
        .iter()
        .cloned()
        .map(|input| record(input, text("base"), None))
        .collect();
    for index in 0..keys - hosts {
        let primary = match index {
            0 => 1,
            index if index.is_multiple_of(2) => 0,
            index => 2 + index % (hosts - 2),
        };
        let inputs = std::iter::once(primary)
            .chain(
                (0..hosts - 2)
                    .map(|offset| 2 + (index + offset) % (hosts - 2))
                    .filter(|candidate| *candidate != primary),
            )
            .take(references)
            .map(|input| Expression::Ref(roots[input].clone()))
            .collect();
        definitions.push(record(
            key(format!("V{index:05}")),
            ConfigValue::Missing {},
            Some(Expression::Concat(inputs)),
        ));
    }
    definitions
}

fn timed<T>(execute: impl FnOnce() -> T) -> (T, f64) {
    let started = Instant::now();
    let result = execute();
    (result, started.elapsed().as_secs_f64())
}

fn verify(
    full: &ModelResolution,
    updated: &ModelResolution,
    stats: UpdateStats,
    expected_keys: usize,
    expected_links: usize,
) {
    assert!(!full.exhausted && full.cycles.is_empty());
    assert_eq!(full.links.len(), expected_links);
    assert_eq!(stats.evaluated_keys, expected_keys);
    assert!(!stats.full_rebuild);
    assert_eq!(
        serde_json::to_vec(full).unwrap(),
        serde_json::to_vec(updated).unwrap()
    );
}

fn run_case(
    rows: &mut Vec<ResultRow>,
    keys: usize,
    references: usize,
    root: usize,
    edit: &'static str,
    repetitions: usize,
) {
    let base = fixture(keys, references);
    let derived = keys - keys / 3;
    let expected_keys = if root == 0 { 1 + (derived - 1) / 2 } else { 2 };
    let rules = PrecedenceRules::new();
    let sensitive = BTreeSet::new();
    let mut index =
        IncrementalResolver::new(base.clone(), rules.clone(), sensitive.clone(), MAX_WORK).unwrap();
    for repetition in 0..repetitions {
        let mut edited = base.clone();
        let value = if repetition.is_multiple_of(2) {
            "first"
        } else {
            "second"
        };
        edited[root].definition.value = text(value);
        let snapshot = edited.clone();
        let rebuild = || timed(|| resolve_model(&edited, &rules, &sensitive, MAX_WORK).unwrap());
        let update = || timed(|| index.update(snapshot).unwrap());
        let ((full, full_seconds), (stats, incremental_seconds)) = if repetition.is_multiple_of(2) {
            (rebuild(), update())
        } else {
            let updated = update();
            (rebuild(), updated)
        };
        assert_eq!(full.values.len(), keys);
        assert_eq!(full.value(&edited[root].definition.key), &text(value));
        verify(
            &full,
            index.result(),
            stats,
            expected_keys,
            derived * references,
        );
        rows.push(ResultRow {
            keys,
            references,
            edit,
            repetition,
            links: full.links.len(),
            evaluated_keys: stats.evaluated_keys,
            expected_evaluated_keys: expected_keys,
            full_rebuild: stats.full_rebuild,
            incremental_seconds,
            full_seconds,
        });
    }
}

fn main() {
    let repetitions = env::args()
        .nth(1)
        .map_or(Ok(5), |value| value.parse())
        .unwrap();
    assert!((5..=30).contains(&repetitions));
    let mut rows = Vec::new();
    for keys in [100, 1_000, 10_000] {
        for references in [1, 6] {
            run_case(&mut rows, keys, references, 1, "local", repetitions);
            run_case(&mut rows, keys, references, 0, "shared", repetitions);
        }
    }
    serde_json::to_writer(std::io::stdout().lock(), &rows).unwrap();
}
