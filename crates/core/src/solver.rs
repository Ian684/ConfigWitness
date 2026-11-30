use crate::{
    ConfigValue, KeyId, Rule, RuleExpr, Truth,
    dotenv::looks_sensitive,
    rules::{validate_key, validate_scalar},
    witness_validation::counterexample,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum DomainVersion {
    #[serde(rename = "confsequence-domain/1", alias = "configwitness-domain/1")]
    V1,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainBook {
    pub schema_version: DomainVersion,
    pub variables: Vec<FiniteVariable>,
    #[serde(default)]
    pub assumptions: Vec<RuleExpr>,
    #[serde(default)]
    pub baseline: Vec<Assignment>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiniteVariable {
    pub key: KeyId,
    pub weight: u32,
    pub values: Vec<ConfigValue>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub key: KeyId,
    pub value: ConfigValue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomainError {
    Format,
    Limit,
    Sensitive,
    Unsupported,
}

#[derive(Clone, Copy, Debug)]
pub struct SearchBudget {
    pub max_results: usize,
    pub max_nodes: usize,
    pub timeout: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchStrategy {
    Full,
    Sliced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchStatus {
    Sat,
    Unsat,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchReason {
    InfeasibleAssumptions,
    UnmodelledValue,
    BaselineUnavailable,
    SensitiveInput,
    InvalidInput,
    NodeLimit,
    Timeout,
    Cancelled,
    VerificationFailed,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Witness {
    pub rule_id: String,
    pub cost: u64,
    pub assignment: Vec<Assignment>,
    pub delta: Vec<Assignment>,
}

#[derive(Debug, Serialize)]
pub struct SearchReport {
    pub rule_id: String,
    pub status: SearchStatus,
    pub reason: Option<SearchReason>,
    pub complete: bool,
    pub feasible: bool,
    pub visited_nodes: usize,
    pub optimal: bool,
    pub strategy: SearchStrategy,
    pub sliced_variables: usize,
    pub witnesses: Vec<Witness>,
}

impl DomainBook {
    pub fn parse_json(bytes: &[u8]) -> Result<Self, DomainError> {
        if bytes.len() > 128 * 1024 {
            return Err(DomainError::Limit);
        }
        let domain: Self = serde_json::from_slice(bytes).map_err(|_| DomainError::Format)?;
        domain.validate()?;
        Ok(domain)
    }

    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if self.variables.len() > 64 || self.assumptions.len() > 128 || self.baseline.len() > 128 {
            return Err(DomainError::Limit);
        }
        let mut keys = BTreeSet::new();
        let mut value_count = 0;
        for variable in &self.variables {
            validate_key(&variable.key).map_err(|_| DomainError::Format)?;
            if looks_sensitive(&variable.key.name) {
                return Err(DomainError::Sensitive);
            }
            if !keys.insert(&variable.key) || variable.weight == 0 || variable.values.is_empty() {
                return Err(DomainError::Format);
            }
            value_count += variable.values.len();
            if variable.values.len() > 64 || value_count > 1024 {
                return Err(DomainError::Limit);
            }
            let mut distinct = BTreeSet::new();
            for value in &variable.values {
                validate_value(value)?;
                let encoded = serde_json::to_vec(value).map_err(|_| DomainError::Format)?;
                if !distinct.insert(encoded) {
                    return Err(DomainError::Format);
                }
            }
        }
        let mut defaults = BTreeSet::new();
        for binding in &self.baseline {
            validate_key(&binding.key).map_err(|_| DomainError::Format)?;
            validate_value(&binding.value)?;
            if looks_sensitive(&binding.key.name) {
                return Err(DomainError::Sensitive);
            }
            if !defaults.insert(&binding.key) {
                return Err(DomainError::Format);
            }
        }
        let mut budget = 4096usize;
        for assumption in &self.assumptions {
            assumption
                .validate(0, &mut budget)
                .map_err(|_| DomainError::Format)?;
        }
        Ok(())
    }
}

fn validate_value(value: &ConfigValue) -> Result<(), DomainError> {
    match value {
        ConfigValue::Known { value } => validate_scalar(value).map_err(|_| DomainError::Limit),
        ConfigValue::Missing {} | ConfigValue::Null {} => Ok(()),
        _ => Err(DomainError::Unsupported),
    }
}

/// Use only explicit domain values. Missing, empty, and null remain separate.
pub fn find_counterexamples(
    rule: &Rule,
    domain: &DomainBook,
    baseline: &BTreeMap<KeyId, ConfigValue>,
    budget: SearchBudget,
) -> SearchReport {
    find_counterexamples_with_strategy(rule, domain, baseline, budget, SearchStrategy::Full)
}

pub fn find_counterexamples_with_strategy(
    rule: &Rule,
    domain: &DomainBook,
    baseline: &BTreeMap<KeyId, ConfigValue>,
    budget: SearchBudget,
    strategy: SearchStrategy,
) -> SearchReport {
    search_counterexamples(rule, domain, baseline, budget, strategy, &|| false)
}

/// Search the full domain and check for cancellation before visiting each node.
pub fn find_counterexamples_until(
    rule: &Rule,
    domain: &DomainBook,
    baseline: &BTreeMap<KeyId, ConfigValue>,
    budget: SearchBudget,
    stop: &dyn Fn() -> bool,
) -> SearchReport {
    search_counterexamples(rule, domain, baseline, budget, SearchStrategy::Full, stop)
}

fn search_counterexamples(
    rule: &Rule,
    domain: &DomainBook,
    baseline: &BTreeMap<KeyId, ConfigValue>,
    budget: SearchBudget,
    strategy: SearchStrategy,
    stop: &dyn Fn() -> bool,
) -> SearchReport {
    let failed = |reason| SearchReport {
        rule_id: rule.id.clone(),
        status: SearchStatus::Unknown,
        reason: Some(reason),
        feasible: false,
        complete: false,
        optimal: false,
        visited_nodes: 0,
        witnesses: Vec::new(),
        strategy: SearchStrategy::Full,
        sliced_variables: 0,
    };
    let mut expression_budget = 4096usize;
    if budget.max_nodes == 0
        || budget.max_results == 0
        || budget.max_results > 20
        || budget.max_nodes > 1_000_000
        || budget.timeout > Duration::from_secs(600)
        || rule
            .when
            .iter()
            .chain(std::iter::once(&rule.requires))
            .any(|expr| expr.validate(0, &mut expression_budget).is_err())
    {
        return failed(SearchReason::InvalidInput);
    }
    if let Err(error) = domain.validate() {
        return failed(if error == DomainError::Sensitive {
            SearchReason::SensitiveInput
        } else {
            SearchReason::InvalidInput
        });
    }
    let mut baseline = baseline.clone();
    for binding in &domain.baseline {
        if matches!(baseline.get(&binding.key), Some(ConfigValue::Redacted {})) {
            return failed(SearchReason::SensitiveInput);
        }
        baseline.insert(binding.key.clone(), binding.value.clone());
    }
    let mut variables = domain.variables.iter().collect::<Vec<_>>();
    variables.sort_by(|left, right| left.key.cmp(&right.key));
    for variable in &variables {
        match baseline.get(&variable.key) {
            Some(ConfigValue::Redacted {}) => return failed(SearchReason::SensitiveInput),
            Some(value) if validate_value(value).is_ok() => {}
            _ => return failed(SearchReason::BaselineUnavailable),
        }
    }

    let mut model = baseline.clone();
    for variable in &variables {
        model.remove(&variable.key);
    }
    let mut extension = Vec::new();
    let mut extension_cost = 0;
    if strategy == SearchStrategy::Sliced && budget.max_results == 1 {
        let mut relevant = rule.keys();
        relevant.extend(domain.assumptions.iter().flat_map(RuleExpr::keys));
        variables.retain(|variable| {
            if relevant.contains(&variable.key) {
                return true;
            }
            let previous = &baseline[&variable.key];
            let value = variable
                .values
                .iter()
                .find(|value| *value == previous)
                .unwrap_or(&variable.values[0]);
            extension_cost += u64::from(variable.weight) * u64::from(value != previous);
            extension.push(Assignment {
                key: variable.key.clone(),
                value: value.clone(),
            });
            model.insert(variable.key.clone(), value.clone());
            false
        });
    }
    let sliced_variables = extension.len();
    let mut search = Search {
        rule,
        domain,
        baseline: &baseline,
        variables,
        extension,
        model,
        budget,
        stop,
        started: Instant::now(),
        nodes: 0,
        feasible: false,
        assumption_unknown: false,
        unknown: false,
        interrupted: None,
        witnesses: Vec::new(),
    };
    search.visit(0, extension_cost);
    let complete = search.interrupted.is_none();
    let (status, reason) = if !search.witnesses.is_empty() {
        (SearchStatus::Sat, search.interrupted)
    } else if let Some(reason) = search.interrupted {
        (SearchStatus::Unknown, Some(reason))
    } else if search.unknown || (!search.feasible && search.assumption_unknown) {
        (SearchStatus::Unknown, Some(SearchReason::UnmodelledValue))
    } else if !search.feasible {
        (
            SearchStatus::Unknown,
            Some(SearchReason::InfeasibleAssumptions),
        )
    } else {
        (SearchStatus::Unsat, None)
    };
    SearchReport {
        rule_id: rule.id.clone(),
        status,
        reason,
        complete,
        feasible: search.feasible,
        visited_nodes: search.nodes,
        optimal: status == SearchStatus::Sat && complete && !search.unknown,
        strategy: if sliced_variables > 0 {
            SearchStrategy::Sliced
        } else {
            SearchStrategy::Full
        },
        sliced_variables,
        witnesses: search.witnesses,
    }
}

struct Search<'a> {
    rule: &'a Rule,
    domain: &'a DomainBook,
    baseline: &'a BTreeMap<KeyId, ConfigValue>,
    variables: Vec<&'a FiniteVariable>,
    extension: Vec<Assignment>,
    model: BTreeMap<KeyId, ConfigValue>,
    budget: SearchBudget,
    stop: &'a dyn Fn() -> bool,
    started: Instant,
    nodes: usize,
    feasible: bool,
    assumption_unknown: bool,
    unknown: bool,
    interrupted: Option<SearchReason>,
    witnesses: Vec<Witness>,
}

impl Search<'_> {
    fn visit(&mut self, level: usize, cost: u64) {
        if (self.stop)() {
            self.interrupted = Some(SearchReason::Cancelled);
            return;
        }
        if self.nodes >= self.budget.max_nodes {
            self.interrupted = Some(SearchReason::NodeLimit);
            return;
        }
        if self.started.elapsed() >= self.budget.timeout {
            self.interrupted = Some(SearchReason::Timeout);
            return;
        }
        self.nodes += 1;
        if self.witnesses.len() == self.budget.max_results
            && self
                .witnesses
                .last()
                .is_some_and(|witness| cost >= witness.cost)
        {
            return;
        }
        let assumptions = self
            .domain
            .assumptions
            .iter()
            .fold(Truth::True, |value, expression| {
                value.and(expression.evaluate(&self.model))
            });
        if assumptions == Truth::False {
            return;
        }
        let satisfied = self.rule.satisfied(&self.model);
        if self.feasible && satisfied == Truth::True {
            return;
        }
        let Some(variable) = self.variables.get(level).copied() else {
            self.receive(assumptions, satisfied, cost);
            return;
        };
        let baseline = &self.baseline[&variable.key];
        // Visit the baseline choice first, then alternatives in declared order.
        for value in variable
            .values
            .iter()
            .filter(|value| *value == baseline)
            .chain(variable.values.iter().filter(|value| *value != baseline))
        {
            let next_cost = cost + u64::from(variable.weight) * u64::from(value != baseline);
            self.model.insert(variable.key.clone(), value.clone());
            self.visit(level + 1, next_cost);
            if self.interrupted.is_some() {
                break;
            }
        }
        self.model.remove(&variable.key);
    }

    fn receive(&mut self, assumptions: Truth, satisfied: Truth, cost: u64) {
        self.feasible |= assumptions == Truth::True;
        self.assumption_unknown |= assumptions == Truth::Unknown;
        self.unknown |= (assumptions == Truth::Unknown && satisfied != Truth::True)
            || (assumptions == Truth::True && satisfied == Truth::Unknown);
        if (assumptions, satisfied) != (Truth::True, Truth::False) {
            return;
        }
        let mut assignment: Vec<_> = self
            .variables
            .iter()
            .map(|variable| Assignment {
                key: variable.key.clone(),
                value: self.model[&variable.key].clone(),
            })
            .collect();
        assignment.extend_from_slice(&self.extension);
        assignment.sort_by(|left, right| left.key.cmp(&right.key));
        let delta = assignment
            .iter()
            .filter(|entry| self.baseline.get(&entry.key) != Some(&entry.value))
            .cloned()
            .collect();
        let witness = Witness {
            rule_id: self.rule.id.clone(),
            cost,
            assignment,
            delta,
        };
        if !verify(self.rule, self.domain, self.baseline, &witness) {
            self.interrupted = Some(SearchReason::VerificationFailed);
            return;
        }
        let index = self
            .witnesses
            .partition_point(|current| current.cost <= cost);
        self.witnesses.insert(index, witness);
        self.witnesses.truncate(self.budget.max_results);
    }
}

/// Validate the complete assignment, declared cost, and rule independently.
pub fn verify_witness(
    rule: &Rule,
    domain: &DomainBook,
    baseline: &BTreeMap<KeyId, ConfigValue>,
    witness: &Witness,
) -> bool {
    if domain.validate().is_err() {
        return false;
    }
    let mut baseline = baseline.clone();
    for entry in &domain.baseline {
        if matches!(baseline.get(&entry.key), Some(ConfigValue::Redacted {})) {
            return false;
        }
        baseline.insert(entry.key.clone(), entry.value.clone());
    }
    verify(rule, domain, &baseline, witness)
}

fn verify(
    rule: &Rule,
    domain: &DomainBook,
    baseline: &BTreeMap<KeyId, ConfigValue>,
    witness: &Witness,
) -> bool {
    if witness.rule_id != rule.id || witness.assignment.len() != domain.variables.len() {
        return false;
    }
    let variables = domain
        .variables
        .iter()
        .map(|variable| (&variable.key, variable))
        .collect::<BTreeMap<_, _>>();
    let mut seen = BTreeSet::new();
    let mut model = baseline.clone();
    let mut delta = Vec::new();
    let mut cost = 0;
    for assigned in &witness.assignment {
        let Some(variable) = variables.get(&assigned.key) else {
            return false;
        };
        let Some(previous) = baseline.get(&assigned.key) else {
            return false;
        };
        if validate_value(previous).is_err()
            || !seen.insert(&assigned.key)
            || !variable.values.contains(&assigned.value)
        {
            return false;
        }
        if *previous != assigned.value {
            cost += u64::from(variable.weight);
            delta.push(assigned.clone());
        }
        model.insert(assigned.key.clone(), assigned.value.clone());
    }
    cost == witness.cost
        && delta == witness.delta
        && counterexample(rule, &domain.assumptions, &model)
}
