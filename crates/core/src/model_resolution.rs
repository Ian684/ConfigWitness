use crate::dotenv::looks_sensitive;
use crate::resolver::resolve_group;
use crate::{
    CandidateStatus, ConfigValue, Definition, DependencyEdge, DependencyGraph, DependencyKind,
    KeyId, LinkGuard, PrecedenceRules, Resolution, ResolutionCandidate, ResolverError, Scalar,
    UnknownReason,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Expression {
    Literal(ConfigValue),
    Ref(KeyId),
    Default {
        value: Box<Expression>,
        fallback: Box<Expression>,
        on_empty: bool,
    },
    Concat(Vec<Expression>),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Predicate {
    Truthy(Expression),
    Exists(Expression),
    Equal(Expression, Expression),
    Not(Box<Predicate>),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ModelDefinition {
    pub definition: Definition,
    pub expression: Option<Expression>,
    pub guard: Option<Predicate>,
}

#[derive(Debug, Serialize)]
pub struct ModelResolution {
    pub values: Vec<Resolution>,
    pub links: Vec<DependencyEdge>,
    pub cycles: Vec<Vec<KeyId>>,
    pub exhausted: bool,
}

impl ModelResolution {
    pub fn value(&self, key: &KeyId) -> &ConfigValue {
        self.values
            .binary_search_by(|item| item.key.cmp(key))
            .ok()
            .map_or(&ConfigValue::Missing {}, |index| &self.values[index].value)
    }
}

struct IndexedDefinition<'a> {
    input: &'a ModelDefinition,
    references: BTreeSet<KeyId>,
    guards: BTreeSet<KeyId>,
    cost: usize,
}

type Groups<'a> = BTreeMap<KeyId, Vec<IndexedDefinition<'a>>>;
type Users = BTreeMap<KeyId, BTreeSet<KeyId>>;
type Values = BTreeMap<KeyId, Option<Resolution>>;

struct Prepared<'a> {
    groups: Groups<'a>,
    downstream: Users,
    total_cost: usize,
}

/// A snapshot cache for dependency-closed recomputation after definition edits.
pub struct IncrementalResolver {
    definitions: Vec<ModelDefinition>,
    precedence: PrecedenceRules,
    sensitive: BTreeSet<KeyId>,
    max_work: usize,
    order: Option<Vec<KeyId>>,
    downstream: Users,
    result: ModelResolution,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UpdateStats {
    pub evaluated_keys: usize,
    pub full_rebuild: bool,
}

impl IncrementalResolver {
    pub fn new(
        definitions: Vec<ModelDefinition>,
        precedence: PrecedenceRules,
        sensitive: BTreeSet<KeyId>,
        max_work: usize,
    ) -> Result<Self, ResolverError> {
        let prepared = prepare(&definitions)?;
        let order = prepared.complete_order(max_work);
        let result = if let Some(order) = &order {
            ordered_resolution(
                &prepared.groups,
                order,
                &precedence,
                &sensitive,
                Values::new(),
            )?
        } else {
            worklist_resolution(&prepared, &precedence, &sensitive, max_work)?
        };
        let downstream = prepared.downstream;
        Ok(Self {
            definitions,
            precedence,
            sensitive,
            max_work,
            order,
            downstream,
            result,
        })
    }

    pub fn result(&self) -> &ModelResolution {
        &self.result
    }

    pub fn update(
        &mut self,
        definitions: Vec<ModelDefinition>,
    ) -> Result<UpdateStats, ResolverError> {
        let prepared = prepare(&definitions)?;
        // The same vertex set and dependency relation admit the same order.
        let reuse_order = self.order.is_some()
            && prepared.within_work_budget(self.max_work)
            && prepared.downstream == self.downstream
            && self
                .result
                .values
                .iter()
                .map(|entry| &entry.key)
                .eq(prepared.groups.keys());
        let new_order = if reuse_order {
            None
        } else {
            prepared.complete_order(self.max_work)
        };
        let order = if reuse_order {
            self.order.as_deref()
        } else {
            new_order.as_deref()
        };
        let (result, stats) = if let Some(order) = order
            && self.order.is_some()
        {
            let affected = changed_closure(
                &self.definitions,
                &definitions,
                &self.downstream,
                &prepared.downstream,
            );
            let seed = self
                .result
                .values
                .iter()
                .filter(|entry| !affected.contains(&entry.key))
                .map(|entry| (entry.key.clone(), Some(entry.clone())))
                .collect();
            let evaluated_keys = order.iter().filter(|key| affected.contains(*key)).count();
            let result = ordered_resolution(
                &prepared.groups,
                order,
                &self.precedence,
                &self.sensitive,
                seed,
            )?;
            (
                result,
                UpdateStats {
                    evaluated_keys,
                    full_rebuild: false,
                },
            )
        } else {
            let result = if let Some(order) = order {
                ordered_resolution(
                    &prepared.groups,
                    order,
                    &self.precedence,
                    &self.sensitive,
                    Values::new(),
                )?
            } else {
                worklist_resolution(&prepared, &self.precedence, &self.sensitive, self.max_work)?
            };
            let evaluated_keys = result
                .values
                .iter()
                .filter(|entry| !entry.candidates.is_empty())
                .count();
            (
                result,
                UpdateStats {
                    evaluated_keys,
                    full_rebuild: true,
                },
            )
        };
        if !reuse_order {
            self.order = new_order;
        }
        self.downstream = prepared.downstream;
        self.definitions = definitions;
        self.result = result;
        Ok(stats)
    }
}

fn changed_closure(
    previous: &[ModelDefinition],
    current: &[ModelDefinition],
    previous_downstream: &Users,
    downstream: &Users,
) -> BTreeSet<KeyId> {
    let mut affected = changed_keys(previous, current);
    let mut queue: VecDeque<_> = affected.iter().cloned().collect();
    while let Some(key) = queue.pop_front() {
        let users = previous_downstream
            .get(&key)
            .into_iter()
            .chain(downstream.get(&key))
            .flatten();
        for user in users {
            if affected.insert(user.clone()) {
                queue.push_back(user.clone());
            }
        }
    }
    affected
}

fn changed_keys(previous: &[ModelDefinition], current: &[ModelDefinition]) -> BTreeSet<KeyId> {
    if previous.len() == current.len()
        && previous
            .iter()
            .zip(current)
            .all(|(left, right)| left.definition.key == right.definition.key)
    {
        return previous
            .iter()
            .zip(current)
            .filter(|(left, right)| left != right)
            .map(|(_, record)| record.definition.key.clone())
            .collect();
    }
    fn by_key(definitions: &[ModelDefinition]) -> BTreeMap<&KeyId, Vec<&ModelDefinition>> {
        let mut map = BTreeMap::<_, Vec<_>>::new();
        for record in definitions {
            map.entry(&record.definition.key).or_default().push(record);
        }
        map
    }
    let previous = by_key(previous);
    let current = by_key(current);
    previous
        .keys()
        .chain(current.keys())
        .filter(|key| previous.get(**key) != current.get(**key))
        .map(|key| (**key).clone())
        .collect()
}

/// Resolve a closed scenario. Declare uncertain external sources explicitly as Unknown.
/// The work budget counts examined definitions and expression nodes on each visit.
pub fn resolve_model(
    definitions: &[ModelDefinition],
    rules: &PrecedenceRules,
    sensitive: &BTreeSet<KeyId>,
    max_work: usize,
) -> Result<ModelResolution, ResolverError> {
    let prepared = prepare(definitions)?;
    if let Some(order) = prepared.complete_order(max_work) {
        ordered_resolution(&prepared.groups, &order, rules, sensitive, Values::new())
    } else {
        worklist_resolution(&prepared, rules, sensitive, max_work)
    }
}

fn prepare(definitions: &[ModelDefinition]) -> Result<Prepared<'_>, ResolverError> {
    if definitions.len() > 65536 {
        return Err(ResolverError::Limit);
    }
    let mut groups = Groups::new();
    let mut downstream = Users::new();
    let mut global_budget = 262144;
    for input in definitions {
        let indexed = index_definition(input, &mut global_budget)?;
        for key in indexed.references.iter().chain(&indexed.guards) {
            downstream
                .entry(key.clone())
                .or_default()
                .insert(input.definition.key.clone());
        }
        groups
            .entry(input.definition.key.clone())
            .or_default()
            .push(indexed);
    }
    Ok(Prepared {
        groups,
        downstream,
        total_cost: 262144 - global_budget,
    })
}

impl Prepared<'_> {
    fn within_work_budget(&self, max_work: usize) -> bool {
        self.total_cost <= max_work.min(1_000_000)
    }

    fn complete_order(&self, max_work: usize) -> Option<Vec<KeyId>> {
        if !self.within_work_budget(max_work) {
            return None;
        }
        let mut dependency_counts = self
            .groups
            .keys()
            .map(|key| (key.clone(), 0))
            .collect::<BTreeMap<_, _>>();
        for (key, users) in &self.downstream {
            if self.groups.contains_key(key) {
                for user in users {
                    *dependency_counts.get_mut(user)? += 1;
                }
            }
        }
        let mut ready: BTreeSet<_> = dependency_counts
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(key, _)| key.clone())
            .collect();
        let mut order = Vec::with_capacity(self.groups.len());
        while let Some(key) = ready.pop_first() {
            for user in self.downstream.get(&key).into_iter().flatten() {
                let count = dependency_counts.get_mut(user)?;
                *count -= 1;
                if *count == 0 {
                    ready.insert(user.clone());
                }
            }
            order.push(key);
        }
        (order.len() == self.groups.len()).then_some(order)
    }
}

fn ordered_resolution(
    groups: &Groups<'_>,
    order: &[KeyId],
    rules: &PrecedenceRules,
    sensitive: &BTreeSet<KeyId>,
    mut values: Values,
) -> Result<ModelResolution, ResolverError> {
    for key in order {
        if !values.contains_key(key) {
            let result = evaluate_group(key, &groups[key], rules, sensitive, &values);
            values.insert(key.clone(), Some(result));
        }
    }
    finish_resolution(groups, values, false)
}

fn worklist_resolution(
    prepared: &Prepared<'_>,
    rules: &PrecedenceRules,
    sensitive: &BTreeSet<KeyId>,
    max_work: usize,
) -> Result<ModelResolution, ResolverError> {
    let Prepared {
        groups, downstream, ..
    } = prepared;
    let mut values = groups
        .keys()
        .map(|key| (key.clone(), None))
        .collect::<BTreeMap<_, _>>();
    let mut queue: VecDeque<_> = groups.keys().cloned().collect();
    let mut queued: BTreeSet<_> = groups.keys().cloned().collect();
    let mut remaining = max_work.min(1_000_000);
    while let Some(key) = queue.front() {
        let group = &groups[key];
        let cost = group.iter().map(|entry| entry.cost).sum();
        let Some(next_budget) = remaining.checked_sub(cost) else {
            break;
        };
        remaining = next_budget;
        let key = queue.pop_front().ok_or(ResolverError::Limit)?;
        queued.remove(&key);
        let selected = evaluate_group(&key, group, rules, sensitive, &values);
        if values[&key]
            .as_ref()
            .map(|previous: &Resolution| &previous.value)
            != Some(&selected.value)
            && let Some(users) = downstream.get(&key)
        {
            for user in users {
                if queued.insert(user.clone()) {
                    queue.push_back(user.clone());
                }
            }
        }
        values.insert(key, Some(selected));
    }
    let exhausted = !queue.is_empty();
    if exhausted {
        while let Some(key) = queue.pop_front() {
            if let Some(users) = downstream.get(&key) {
                for user in users {
                    if queued.insert(user.clone()) {
                        queue.push_back(user.clone());
                    }
                }
            }
        }
        for key in &queued {
            let result = values.get_mut(key).ok_or(ResolverError::Limit)?;
            if let Some(record) = result {
                record.value = unknown(UnknownReason::Limit);
                for candidate in &mut record.candidates {
                    candidate.status = CandidateStatus::Contending;
                }
            } else {
                *result = Some(Resolution {
                    key: key.clone(),
                    value: unknown(UnknownReason::Limit),
                    candidates: Vec::new(),
                });
            }
        }
    }
    finish_resolution(groups, values, exhausted)
}

fn finish_resolution(
    groups: &Groups<'_>,
    mut values: Values,
    exhausted: bool,
) -> Result<ModelResolution, ResolverError> {
    let links = model_links(groups, &values);
    let graph = DependencyGraph::new(groups.keys().cloned(), links.iter().cloned(), 65536)
        .map_err(|_| ResolverError::Limit)?;
    let cycles = graph.cycles();
    for key in cycles.iter().flatten() {
        if let Some(Some(entry)) = values.get_mut(key)
            && entry.value == unknown(UnknownReason::Unavailable)
        {
            entry.value = unknown(UnknownReason::Cycle);
        }
    }
    Ok(ModelResolution {
        values: values.into_values().flatten().collect(),
        links,
        cycles,
        exhausted,
    })
}

fn evaluate_group(
    key: &KeyId,
    group: &[IndexedDefinition<'_>],
    rules: &PrecedenceRules,
    sensitive: &BTreeSet<KeyId>,
    values: &Values,
) -> Resolution {
    let mut active = Vec::new();
    let mut inactive = Vec::new();
    for entry in group {
        let mut candidate = entry.input.definition.clone();
        let guard = entry
            .input
            .guard
            .as_ref()
            .map_or(Truth::Yes, |test| evaluate_guard(test, values));
        match guard {
            Truth::No => inactive.push(candidate),
            Truth::Unknown => {
                candidate.value = unknown(UnknownReason::Unavailable);
                active.push(candidate);
            }
            Truth::Yes => {
                if let Some(expression) = &entry.input.expression {
                    candidate.value = evaluate_expression(expression, values);
                }
                active.push(candidate);
            }
        }
    }
    let secret = sensitive.contains(key)
        || looks_sensitive(&key.name)
        || active
            .iter()
            .chain(&inactive)
            .any(|candidate| matches!(candidate.value, ConfigValue::Redacted {}));
    let mut resolution = if active.is_empty() {
        Resolution {
            key: key.clone(),
            value: ConfigValue::Missing {},
            candidates: Vec::new(),
        }
    } else {
        resolve_group(key, active, rules.get(&key.scope), secret)
    };
    resolution
        .candidates
        .extend(inactive.into_iter().map(|mut definition| {
            if secret && matches!(definition.value, ConfigValue::Known { .. }) {
                definition.value = ConfigValue::Redacted {};
            }
            ResolutionCandidate {
                definition,
                status: CandidateStatus::Inactive,
            }
        }));
    resolution
}

fn model_links(
    groups: &BTreeMap<KeyId, Vec<IndexedDefinition<'_>>>,
    values: &Values,
) -> Vec<DependencyEdge> {
    let mut links = Vec::new();
    for (to, group) in groups {
        for entry in group {
            let guard = match entry
                .input
                .guard
                .as_ref()
                .map(|guard| evaluate_guard(guard, values))
            {
                None => LinkGuard::Always,
                Some(Truth::Yes) => LinkGuard::TrueInModel,
                Some(Truth::No) => LinkGuard::FalseInModel,
                Some(Truth::Unknown) => LinkGuard::Unknown,
            };
            for (from, kind, guard) in entry
                .references
                .iter()
                .map(|key| (key, DependencyKind::References, guard))
                .chain(
                    entry
                        .guards
                        .iter()
                        .map(|key| (key, DependencyKind::Guards, LinkGuard::Always)),
                )
            {
                links.push(DependencyEdge {
                    from: from.clone(),
                    to: to.clone(),
                    kind,
                    guard,
                    evidence: entry.input.definition.evidence,
                    source: entry.input.definition.source.clone(),
                });
            }
        }
    }
    links
}

#[derive(Clone, Copy)]
enum Truth {
    Yes,
    No,
    Unknown,
}

impl From<bool> for Truth {
    fn from(value: bool) -> Self {
        if value { Self::Yes } else { Self::No }
    }
}

fn evaluate_guard(predicate: &Predicate, values: &Values) -> Truth {
    match predicate {
        Predicate::Truthy(value) => match evaluate_expression(value, values) {
            ConfigValue::Known {
                value: Scalar::String(value),
            } => (!value.is_empty()).into(),
            ConfigValue::Known {
                value: Scalar::Integer(value),
            } => (value != 0).into(),
            ConfigValue::Known {
                value: Scalar::Boolean(value),
            } => value.into(),
            ConfigValue::Null {} | ConfigValue::Missing {} => Truth::No,
            _ => Truth::Unknown,
        },
        Predicate::Exists(value) => match evaluate_expression(value, values) {
            ConfigValue::Known { .. } | ConfigValue::Null {} => Truth::Yes,
            ConfigValue::Missing {} => Truth::No,
            _ => Truth::Unknown,
        },
        Predicate::Equal(left, right) => {
            let left = evaluate_expression(left, values);
            let right = evaluate_expression(right, values);
            let comparable = |value: &ConfigValue| {
                matches!(
                    value,
                    ConfigValue::Known { .. } | ConfigValue::Null {} | ConfigValue::Missing {}
                )
            };
            if comparable(&left) && comparable(&right) {
                (left == right).into()
            } else {
                Truth::Unknown
            }
        }
        Predicate::Not(value) => match evaluate_guard(value, values) {
            Truth::Yes => Truth::No,
            Truth::No => Truth::Yes,
            Truth::Unknown => Truth::Unknown,
        },
    }
}

fn evaluate_expression(expression: &Expression, values: &Values) -> ConfigValue {
    match expression {
        Expression::Literal(value) => value.clone(),
        Expression::Ref(key) => match values.get(key) {
            Some(Some(resolved)) => resolved.value.clone(),
            Some(None) => unknown(UnknownReason::Unavailable),
            None => ConfigValue::Missing {},
        },
        Expression::Default {
            value,
            fallback,
            on_empty,
        } => {
            let value = evaluate_expression(value, values);
            if matches!(value, ConfigValue::Missing {})
                || *on_empty
                    && matches!(&value, ConfigValue::Known { value: Scalar::String(value) } if value.is_empty())
            {
                evaluate_expression(fallback, values)
            } else {
                value
            }
        }
        Expression::Concat(parts) => {
            let mut result = String::new();
            for part in parts {
                let next = evaluate_expression(part, values);
                match next {
                    ConfigValue::Known {
                        value: Scalar::String(text),
                    } => {
                        if text.len() > (1024 * 1024usize).saturating_sub(result.len()) {
                            return unknown(UnknownReason::Limit);
                        }
                        result.push_str(&text);
                    }
                    ConfigValue::Redacted {}
                    | ConfigValue::Unknown { .. }
                    | ConfigValue::Conflict { .. } => return next,
                    _ => return unknown(UnknownReason::Unsupported),
                }
            }
            ConfigValue::Known {
                value: Scalar::String(result),
            }
        }
    }
}

fn unknown(reason: UnknownReason) -> ConfigValue {
    ConfigValue::Unknown { reason }
}

fn index_definition<'a>(
    input: &'a ModelDefinition,
    budget: &mut usize,
) -> Result<IndexedDefinition<'a>, ResolverError> {
    let start = *budget;
    charge(budget, 0)?;
    let mut references = BTreeSet::new();
    let mut guards = BTreeSet::new();
    if let Some(expression) = &input.expression {
        expression_keys(expression, &mut references, budget, 0)?;
    }
    if let Some(guard) = &input.guard {
        predicate_keys(guard, &mut guards, budget, 0)?;
    }
    Ok(IndexedDefinition {
        input,
        references,
        guards,
        cost: start - *budget,
    })
}

fn charge(budget: &mut usize, depth: usize) -> Result<(), ResolverError> {
    if depth >= 32 {
        return Err(ResolverError::Limit);
    }
    *budget = budget.checked_sub(1).ok_or(ResolverError::Limit)?;
    Ok(())
}

fn expression_keys(
    expression: &Expression,
    keys: &mut BTreeSet<KeyId>,
    budget: &mut usize,
    depth: usize,
) -> Result<(), ResolverError> {
    charge(budget, depth)?;
    match expression {
        Expression::Literal(_) => {}
        Expression::Ref(key) => {
            keys.insert(key.clone());
        }
        Expression::Default {
            value, fallback, ..
        } => {
            expression_keys(value, keys, budget, depth + 1)?;
            expression_keys(fallback, keys, budget, depth + 1)?;
        }
        Expression::Concat(parts) => {
            for part in parts {
                expression_keys(part, keys, budget, depth + 1)?;
            }
        }
    }
    Ok(())
}

fn predicate_keys(
    predicate: &Predicate,
    keys: &mut BTreeSet<KeyId>,
    budget: &mut usize,
    depth: usize,
) -> Result<(), ResolverError> {
    charge(budget, depth)?;
    match predicate {
        Predicate::Truthy(value) | Predicate::Exists(value) => {
            expression_keys(value, keys, budget, depth + 1)
        }
        Predicate::Equal(left, right) => {
            expression_keys(left, keys, budget, depth + 1)?;
            expression_keys(right, keys, budget, depth + 1)
        }
        Predicate::Not(inner) => predicate_keys(inner, keys, budget, depth + 1),
    }
}
