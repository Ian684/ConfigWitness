use configwitness_core::{
    ConfigValue, DomainBook, FiniteVariable, RuleBook, Scalar, SearchBudget, SearchReason,
    SearchStatus, SearchStrategy, find_counterexamples, find_counterexamples_with_strategy,
    verify_witness,
};
use std::collections::BTreeMap;
use std::time::Duration;

const RULE: &str = r#"{"schema_version":"configwitness-rules/1","rules":[
  {"id":"contract","code":"CW006","severity":"error",
   "requires":{"op":"or","terms":[
      {"op":"truthy","value":{"kind":"key","key":{"scope":"service","owner":"api","name":"CACHE"}}},
      {"op":"truthy","value":{"kind":"key","key":{"scope":"service","owner":"api","name":"FALLBACK"}}}
   ]}
  }]}"#;
const DOMAIN: &str = r#"{"schema_version":"configwitness-domain/1",
 "variables":[
   {"key":{"scope":"service","owner":"api","name":"CACHE"},"weight":2,
    "values":[{"state":"known","value":{"type":"boolean","value":true}},{"state":"known","value":{"type":"boolean","value":false}}]},
   {"key":{"scope":"service","owner":"api","name":"FALLBACK"},"weight":5,
    "values":[{"state":"known","value":{"type":"boolean","value":true}},{"state":"known","value":{"type":"boolean","value":false}}]}
 ]}"#;

fn budget() -> SearchBudget {
    SearchBudget {
        max_results: 4,
        max_nodes: 100,
        timeout: Duration::from_secs(10),
    }
}

#[test]
fn finite_search_matches_an_independent_boolean_enumeration() {
    let rule = RuleBook::parse_json(RULE.as_bytes())
        .unwrap()
        .rules
        .remove(0);
    let domain = DomainBook::parse_json(DOMAIN.as_bytes()).unwrap();
    for baseline_cache in [false, true] {
        for baseline_fallback in [false, true] {
            let baseline = domain
                .variables
                .iter()
                .zip([baseline_cache, baseline_fallback])
                .map(|(input, value)| {
                    (
                        input.key.clone(),
                        ConfigValue::Known {
                            value: Scalar::Boolean(value),
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>();
            let independent = [false, true]
                .into_iter()
                .flat_map(|cache| {
                    [false, true].into_iter().filter_map(move |fallback| {
                        (!cache && !fallback).then_some(
                            2 * u64::from(cache != baseline_cache)
                                + 5 * u64::from(fallback != baseline_fallback),
                        )
                    })
                })
                .collect::<Vec<_>>();
            let result = find_counterexamples(&rule, &domain, &baseline, budget());
            assert_eq!(result.status, SearchStatus::Sat);
            assert_eq!(
                result
                    .witnesses
                    .iter()
                    .map(|witness| witness.cost)
                    .collect::<Vec<_>>(),
                independent
            );
            assert!(result.complete);
            assert!(verify_witness(
                &rule,
                &domain,
                &baseline,
                &result.witnesses[0]
            ));
            let mut tampered = result.witnesses[0].clone();
            tampered.cost += 1;
            assert!(!verify_witness(&rule, &domain, &baseline, &tampered));
        }
    }
}

#[test]
fn slicing_keeps_assumptions_and_extends_the_witness_in_the_full_domain() {
    let mut domain = DomainBook::parse_json(DOMAIN.as_bytes()).unwrap();
    let rule = RuleBook::parse_json(RULE.as_bytes())
        .unwrap()
        .rules
        .remove(0);
    let extra = |name: &str| {
        let mut key = domain.variables[0].key.clone();
        key.name = name.into();
        FiniteVariable {
            key,
            weight: 1,
            values: domain.variables[0].values.clone(),
        }
    };
    let independent = extra("DEBUG");
    let required = extra("GATE");
    domain
        .assumptions
        .push(configwitness_core::RuleExpr::Truthy {
            value: configwitness_core::RuleValue::Key {
                key: required.key.clone(),
            },
        });
    domain.variables.extend([independent, required]);
    let baseline = domain
        .variables
        .iter()
        .map(|input| (input.key.clone(), input.values[0].clone()))
        .collect();
    let limits = SearchBudget {
        max_results: 1,
        ..budget()
    };
    let full = find_counterexamples(&rule, &domain, &baseline, limits);
    let sliced = find_counterexamples_with_strategy(
        &rule,
        &domain,
        &baseline,
        limits,
        SearchStrategy::Sliced,
    );
    assert_eq!(sliced.sliced_variables, 1);
    assert_eq!(sliced.status, full.status);
    assert_eq!(sliced.witnesses[0].cost, full.witnesses[0].cost);
    assert_eq!(sliced.witnesses[0].assignment, full.witnesses[0].assignment);
    assert!(sliced.visited_nodes < full.visited_nodes);
    assert!(verify_witness(
        &rule,
        &domain,
        &baseline,
        &sliced.witnesses[0]
    ));
}

#[test]
fn search_distinguishes_unsat_infeasible_unknown_and_budget_exhaustion() {
    let mut domain = DomainBook::parse_json(DOMAIN.as_bytes()).unwrap();
    let rule = RuleBook::parse_json(RULE.as_bytes())
        .unwrap()
        .rules
        .remove(0);
    let baseline = domain
        .variables
        .iter()
        .map(|input| (input.key.clone(), input.values[0].clone()))
        .collect();
    let limited = find_counterexamples(
        &rule,
        &domain,
        &baseline,
        SearchBudget {
            max_nodes: 1,
            ..budget()
        },
    );
    assert_eq!(limited.status, SearchStatus::Unknown);
    assert_eq!(limited.reason, Some(SearchReason::NodeLimit));
    let visits = std::cell::Cell::new(0);
    let cancelled = configwitness_core::find_counterexamples_until(
        &rule,
        &domain,
        &baseline,
        budget(),
        &|| {
            visits.set(visits.get() + 1);
            visits.get() >= 2
        },
    );
    assert_eq!(cancelled.reason, Some(SearchReason::Cancelled));
    assert!(!cancelled.complete);
    assert_eq!(cancelled.visited_nodes, 1);
    let timeout = find_counterexamples(
        &rule,
        &domain,
        &baseline,
        SearchBudget {
            timeout: Duration::ZERO,
            ..budget()
        },
    );
    assert_eq!(timeout.status, SearchStatus::Unknown);
    assert_eq!(timeout.reason, Some(SearchReason::Timeout));
    assert_eq!(
        find_counterexamples(&rule, &domain, &BTreeMap::new(), budget()).reason,
        Some(SearchReason::BaselineUnavailable)
    );
    domain.variables[0].values.truncate(1);
    let unsat = find_counterexamples(&rule, &domain, &baseline, budget());
    assert_eq!(unsat.status, SearchStatus::Unsat);
    domain.assumptions.push(configwitness_core::RuleExpr::Not {
        term: Box::new(rule.requires.clone()),
    });
    let infeasible = find_counterexamples(&rule, &domain, &baseline, budget());
    assert_eq!(infeasible.status, SearchStatus::Unknown);
    assert_eq!(infeasible.reason, Some(SearchReason::InfeasibleAssumptions));
}
