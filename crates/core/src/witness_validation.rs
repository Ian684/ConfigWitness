use crate::{Comparison, ConfigValue, KeyId, Rule, RuleExpr, RuleValue, Scalar, ScalarType};
use std::collections::BTreeMap;

type Assignment = BTreeMap<KeyId, ConfigValue>;

pub(crate) fn counterexample(rule: &Rule, assumptions: &[RuleExpr], values: &Assignment) -> bool {
    assumptions
        .iter()
        .all(|expression| evaluate(expression, values) == Some(true))
        && rule
            .when
            .as_ref()
            .is_none_or(|expression| evaluate(expression, values) == Some(true))
        && evaluate(&rule.requires, values) == Some(false)
}

fn scalar<'a>(value: &'a RuleValue, assignment: &'a Assignment) -> Option<&'a Scalar> {
    match value {
        RuleValue::Literal { value } => Some(value),
        RuleValue::Key { key } => {
            let ConfigValue::Known { value } = assignment.get(key)? else {
                return None;
            };
            Some(value)
        }
    }
}

fn evaluate(expression: &RuleExpr, assignment: &Assignment) -> Option<bool> {
    Some(match expression {
        RuleExpr::Exists { key } => match assignment.get(key)? {
            ConfigValue::Missing {} => false,
            ConfigValue::Known { .. } | ConfigValue::Null {} => true,
            _ => return None,
        },
        RuleExpr::Truthy { value } => match scalar(value, assignment) {
            Some(Scalar::Boolean(value)) => *value,
            Some(Scalar::Integer(value)) => *value != 0,
            Some(Scalar::String(value)) => value.chars().next().is_some(),
            None => match value {
                RuleValue::Key { key }
                    if matches!(assignment.get(key), Some(ConfigValue::Null {})) =>
                {
                    false
                }
                _ => return None,
            },
        },
        RuleExpr::IsType { value, expected } => matches!(
            (scalar(value, assignment)?, expected),
            (Scalar::Boolean(_), ScalarType::Boolean)
                | (Scalar::Integer(_), ScalarType::Integer)
                | (Scalar::String(_), ScalarType::String)
        ),
        RuleExpr::Compare {
            operation,
            left,
            right,
        } => match (scalar(left, assignment)?, scalar(right, assignment)?) {
            (Scalar::Integer(left), Scalar::Integer(right)) => relation(*operation, left, right),
            (Scalar::String(left), Scalar::String(right)) => relation(*operation, left, right),
            (Scalar::Boolean(left), Scalar::Boolean(right)) => match operation {
                Comparison::Equal => left == right,
                Comparison::NotEqual => left != right,
                _ => return None,
            },
            _ => return None,
        },
        RuleExpr::OneOf { value, allowed } => {
            let actual = scalar(value, assignment)?;
            allowed.iter().any(|candidate| candidate == actual)
        }
        RuleExpr::Range {
            value,
            minimum,
            maximum,
        } => {
            matches!(scalar(value, assignment)?, Scalar::Integer(value) if value >= minimum && value <= maximum)
        }
        RuleExpr::And { terms } => return membership(terms, assignment, false),
        RuleExpr::Or { terms } => return membership(terms, assignment, true),
        RuleExpr::Not { term } => !evaluate(term, assignment)?,
    })
}

fn relation<T: Ord>(operation: Comparison, left: &T, right: &T) -> bool {
    match operation {
        Comparison::Equal => left == right,
        Comparison::NotEqual => left != right,
        Comparison::Less => left < right,
        Comparison::LessEqual => left <= right,
        Comparison::Greater => left > right,
        Comparison::GreaterEqual => left >= right,
    }
}

fn membership(terms: &[RuleExpr], values: &Assignment, decisive: bool) -> Option<bool> {
    let mut unknown = false;
    for term in terms {
        match evaluate(term, values) {
            Some(value) if value == decisive => return Some(value),
            None => unknown = true,
            _ => {}
        }
    }
    (!unknown).then_some(!decisive)
}
