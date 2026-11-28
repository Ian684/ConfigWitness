use crate::dotenv::looks_sensitive;
use crate::{ConfigValue, Scalar, UnknownReason};
use std::collections::BTreeMap;

#[derive(Debug, Eq, PartialEq)]
pub enum ComposeInterpolationError {
    Syntax,
    Required(String),
    Limit,
}

type Interpolation = Result<ConfigValue, ComposeInterpolationError>;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ReferenceRole {
    Condition,
    Value,
    Required,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum OperandEvaluation {
    Conditional,
    Eager,
    Validation,
}

/// Evaluate a Compose scalar against an explicitly complete host interpolation map.
/// Omitted names are unset. Consumers with incomplete information can supply Unknown.
pub fn interpolate_compose(
    text: &str,
    host: &BTreeMap<String, ConfigValue>,
    max_output_bytes: usize,
) -> Interpolation {
    interpolate_with_lookup(text, &|name, _, _| host.get(name), max_output_bytes)
}

pub(crate) fn interpolate_with_lookup<'v>(
    text: &str,
    lookup: &impl Fn(&str, ReferenceRole, bool) -> Option<&'v ConfigValue>,
    max_output_bytes: usize,
) -> Interpolation {
    interpolate(text, lookup, max_output_bytes, OperandEvaluation::Eager)
}

pub(crate) fn interpolate_dockerfile<'v>(
    text: &str,
    lookup: &impl Fn(&str) -> Option<&'v ConfigValue>,
    max_output_bytes: usize,
) -> Interpolation {
    interpolate(
        text,
        &|name, _, _| lookup(name),
        max_output_bytes,
        OperandEvaluation::Conditional,
    )
}

fn interpolate<'v>(
    text: &str,
    lookup: &impl Fn(&str, ReferenceRole, bool) -> Option<&'v ConfigValue>,
    max_output_bytes: usize,
    evaluation: OperandEvaluation,
) -> Interpolation {
    const HARD_LIMIT: usize = 1024 * 1024;
    if text.len() > HARD_LIMIT {
        return Err(ComposeInterpolationError::Limit);
    }
    expand(
        text,
        lookup,
        max_output_bytes.min(HARD_LIMIT),
        0,
        evaluation,
    )
}

fn expand<'v>(
    mut text: &str,
    lookup: &impl Fn(&str, ReferenceRole, bool) -> Option<&'v ConfigValue>,
    max: usize,
    depth: usize,
    evaluation: OperandEvaluation,
) -> Interpolation {
    if depth >= 16 {
        return Err(ComposeInterpolationError::Limit);
    }
    let mut output = String::new();
    let mut unresolved = None;
    while let Some((plain, after_dollar)) = text.split_once('$') {
        append(&mut output, plain, max)?;
        if let Some(tail) = after_dollar.strip_prefix('$') {
            append(&mut output, "$", max)?;
            text = tail;
            continue;
        }
        let (replacement, tail) = if let Some(inside) = after_dollar.strip_prefix('{') {
            let (expression, tail) = close_brace(inside)?;
            (
                evaluate(expression, lookup, max - output.len(), depth, evaluation)?,
                tail,
            )
        } else if let Some((name, tail)) = variable(after_dollar) {
            (
                evaluate(name, lookup, max - output.len(), depth, evaluation)?,
                tail,
            )
        } else {
            append(&mut output, "$", max)?;
            text = after_dollar;
            continue;
        };
        match replacement {
            ConfigValue::Known {
                value: Scalar::String(value),
            } => append(&mut output, &value, max)?,
            other => {
                // An unknown value does not bypass validation of the rest of the scalar.
                unresolved.get_or_insert(other);
            }
        }
        text = tail;
    }
    append(&mut output, text, max)?;
    Ok(unresolved.unwrap_or_else(|| string(output)))
}

fn evaluate<'v>(
    expression: &str,
    lookup: &impl Fn(&str, ReferenceRole, bool) -> Option<&'v ConfigValue>,
    max: usize,
    depth: usize,
    evaluation: OperandEvaluation,
) -> Interpolation {
    let (name, operator) = variable(expression).ok_or(ComposeInterpolationError::Syntax)?;
    let (require_nonempty, operator) = operator
        .strip_prefix(':')
        .map_or((false, operator), |rest| (true, rest));
    let operation = operator.as_bytes().first().copied();
    if operation.is_some_and(|byte| !matches!(byte, b'-' | b'+' | b'?'))
        || require_nonempty && operation.is_none()
    {
        return Err(ComposeInterpolationError::Syntax);
    }
    let role = match operation {
        Some(b'-' | b'+') => ReferenceRole::Condition,
        Some(b'?') => ReferenceRole::Required,
        _ => ReferenceRole::Value,
    };
    let current = match lookup(name, role, evaluation != OperandEvaluation::Validation) {
        None | Some(ConfigValue::Missing {} | ConfigValue::Null {}) => Ok(None),
        Some(_) if looks_sensitive(name) => Err(ConfigValue::Redacted {}),
        Some(ConfigValue::Known {
            value: Scalar::String(value),
        }) => Ok(Some(value.as_str())),
        Some(ConfigValue::Known { .. }) => Err(ConfigValue::Unknown {
            reason: UnknownReason::Unsupported,
        }),
        Some(other) => Err(other.clone()),
    };
    let set = current
        .as_ref()
        .ok()
        .map(|value| value.is_some_and(|value| !require_nonempty || !value.is_empty()));
    let uses_operand = matches!(
        (operation, set),
        (Some(b'-'), Some(false)) | (Some(b'+'), Some(true))
    );
    if uses_operand {
        return expand(&operator[1..], lookup, max, depth + 1, evaluation);
    }
    // Compose validates nested operands even when their values are discarded.
    if evaluation != OperandEvaluation::Conditional
        && let Some(operand) = operator.get(1..)
        && operand.contains('$')
    {
        expand(
            operand,
            lookup,
            max,
            depth + 1,
            OperandEvaluation::Validation,
        )?;
    }
    let current = match current {
        Ok(current) => current,
        Err(unresolved) => return Ok(unresolved),
    };
    match operation {
        Some(b'+') => Ok(string(String::new())),
        Some(b'?') if set == Some(false) => {
            Err(ComposeInterpolationError::Required(name.to_owned()))
        }
        _ => {
            let value = current.unwrap_or("");
            if value.len() > max {
                return Err(ComposeInterpolationError::Limit);
            }
            Ok(string(value.to_owned()))
        }
    }
}

fn variable(input: &str) -> Option<(&str, &str)> {
    let mut bytes = input.bytes();
    let first = bytes.next()?;
    if !first.is_ascii_alphabetic() && first != b'_' {
        return None;
    }
    let len = 1 + bytes
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        .count();
    Some(input.split_at(len))
}

fn close_brace(input: &str) -> Result<(&str, &str), ComposeInterpolationError> {
    let mut bytes = input.bytes().enumerate().peekable();
    let mut depth = 0;
    while let Some((index, byte)) = bytes.next() {
        match byte {
            b'$' if bytes.next_if(|(_, next)| *next == b'$').is_some() => {}
            b'$' if bytes.next_if(|(_, next)| *next == b'{').is_some() => depth += 1,
            b'}' if depth == 0 => return Ok((&input[..index], &input[index + 1..])),
            b'}' => depth -= 1,
            _ => {}
        }
    }
    Err(ComposeInterpolationError::Syntax)
}

fn string(value: String) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value),
    }
}

fn append(output: &mut String, value: &str, max: usize) -> Result<(), ComposeInterpolationError> {
    if value.len() > max - output.len() {
        return Err(ComposeInterpolationError::Limit);
    }
    output.push_str(value);
    Ok(())
}
