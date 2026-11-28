use crate::compose::interpolate_dockerfile;
use crate::dotenv::looks_sensitive;
use crate::{
    ComposeInterpolationError, ConfigValue, RelativePath, Scalar, SourceSpan, UnknownReason,
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Eq, PartialEq)]
pub enum DockerfileError {
    Limit,
    UnsupportedStatement { line: u32 },
    StageNotFound,
}

#[derive(Clone, Debug, Serialize)]
pub struct DockerEnvBinding {
    pub value: ConfigValue,
    pub source: SourceSpan,
}

#[derive(Clone, Debug, Serialize)]
pub struct DockerEnv {
    pub base_environment_complete: bool,
    pub environment: BTreeMap<String, DockerEnvBinding>,
}

struct Stage {
    alias: Option<String>,
    environment: DockerEnv,
    arguments: BTreeMap<String, ConfigValue>,
}

/// Observe static ENV for a named or zero-based stage.
/// Supports plain FROM, scoped ARG, and modern ENV syntax with backslash continuations.
/// An unsupported statement fails closed if it can change parsing of later lines.
pub fn parse_dockerfile_env(
    input: &str,
    path: &RelativePath,
    stage_selector: &str,
    build_args: &BTreeMap<String, ConfigValue>,
    max_bytes: usize,
) -> Result<DockerEnv, DockerfileError> {
    parse_dockerfile_env_selected(input, path, Some(stage_selector), build_args, max_bytes)
}

pub(crate) fn parse_dockerfile_env_selected(
    input: &str,
    path: &RelativePath,
    stage_selector: Option<&str>,
    build_args: &BTreeMap<String, ConfigValue>,
    max_bytes: usize,
) -> Result<DockerEnv, DockerfileError> {
    let limit = max_bytes.min(1024 * 1024);
    if input.len() > limit {
        return Err(DockerfileError::Limit);
    }
    let mut remaining = limit;
    let mut stages = Vec::<Stage>::new();
    let mut global = Stage {
        alias: None,
        environment: DockerEnv {
            base_environment_complete: true,
            environment: BTreeMap::new(),
        },
        arguments: BTreeMap::new(),
    };
    let mut lines = input
        .split_inclusive('\n')
        .enumerate()
        .scan(0, |offset, (index, raw)| {
            let line = PhysicalLine {
                text: raw.trim_end_matches(['\n', '\r']),
                offset: *offset,
                number: index as u32 + 1,
            };
            *offset += raw.len();
            Some(line)
        });
    while let Some(physical) = lines.next() {
        let line = physical.number;
        let statement = physical.text.trim_start();
        let invalid = || DockerfileError::UnsupportedStatement { line };
        if statement.is_empty() {
            continue;
        }
        if let Some(comment) = statement.strip_prefix('#') {
            if comment
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("escape")
            {
                return Err(invalid());
            }
            continue;
        }
        let mut logical = String::new();
        let mut segments = Vec::new();
        if continuation(physical.text).is_some() {
            let instruction = statement.split_whitespace().next().unwrap_or_default();
            if !instruction.eq_ignore_ascii_case("ENV") {
                return Err(invalid());
            }
            let mut part = physical;
            loop {
                let continued = continuation(part.text);
                let text = continued.unwrap_or(part.text);
                if !text.is_empty() {
                    segments.push((logical.len(), part));
                    logical.push_str(text);
                }
                if continued.is_none() {
                    break;
                }
                part = lines
                    .find(|next| {
                        let text = next.text.trim_start();
                        !text.is_empty() && !text.starts_with('#')
                    })
                    .ok_or_else(invalid)?;
            }
        } else {
            segments.push((0, physical));
            logical.push_str(physical.text);
        }
        let statement = logical.trim_start();
        let boundary = statement
            .find(char::is_whitespace)
            .unwrap_or(statement.len());
        let (instruction, rest) = statement.split_at(boundary);
        let rest = rest.trim_start();
        let remainder_offset = logical.len() - rest.len();
        match instruction.to_ascii_uppercase().as_str() {
            "FROM" => {
                if stages.len() >= 64 {
                    return Err(DockerfileError::Limit);
                }
                let words: Vec<_> = rest.split_whitespace().collect();
                let (base, alias) = match words.as_slice() {
                    [base] if !base.starts_with("--") => (*base, None),
                    [base, as_word, alias]
                        if !base.starts_with("--") && as_word.eq_ignore_ascii_case("as") =>
                    {
                        (*base, Some(alias.to_ascii_lowercase()))
                    }
                    _ => return Err(invalid()),
                };
                let previous = stages.iter().find(|stage| {
                    stage
                        .alias
                        .as_deref()
                        .is_some_and(|name| name.eq_ignore_ascii_case(base))
                });
                if stages
                    .iter()
                    .any(|stage| alias.is_some() && stage.alias == alias)
                {
                    return Err(invalid());
                }
                let mut env = DockerEnv {
                    base_environment_complete: base.eq_ignore_ascii_case("scratch"),
                    environment: BTreeMap::new(),
                };
                let mut arguments = BTreeMap::new();
                if let Some(previous) = previous {
                    env = previous.environment.clone();
                    arguments = previous.arguments.clone();
                }
                stages.push(Stage {
                    alias,
                    environment: env,
                    arguments,
                });
            }
            "ARG" => {
                let (name, default) = rest
                    .split_once('=')
                    .map_or((rest, None), |(key, value)| (key, Some(value)));
                if !is_name(name) {
                    return Err(invalid());
                }
                let context = stages.last().unwrap_or(&global);
                let value = if looks_sensitive(name) {
                    ConfigValue::Redacted {}
                } else if let Some(explicit) = build_args.get(name) {
                    explicit.clone()
                } else if let Some(default) = default {
                    evaluate(default.trim_end(), context, remaining)
                } else {
                    context
                        .arguments
                        .get(name)
                        .or_else(|| global.arguments.get(name))
                        .cloned()
                        .unwrap_or_else(unavailable)
                };
                charge(&value, &mut remaining)?;
                stages
                    .last_mut()
                    .unwrap_or(&mut global)
                    .arguments
                    .insert(name.to_owned(), value);
            }
            "ENV" => {
                let stage = stages.last_mut().ok_or_else(invalid)?;
                let mut assignments = Vec::new();
                for token in lex_words(rest).ok_or_else(invalid)? {
                    let raw_token = &rest[token.clone()];
                    let (name, raw_value) = raw_token.split_once('=').ok_or_else(invalid)?;
                    if !is_name(name) {
                        return Err(invalid());
                    }
                    let value = if looks_sensitive(name) {
                        ConfigValue::Redacted {}
                    } else {
                        evaluate(raw_value, stage, remaining)
                    };
                    charge(&value, &mut remaining)?;
                    let start = remainder_offset + token.start;
                    let end = remainder_offset + token.end;
                    let source = spanning_token(path, &segments, start, end).ok_or_else(invalid)?;
                    assignments.push((name.to_owned(), DockerEnvBinding { value, source }));
                }
                if assignments.is_empty() {
                    return Err(invalid());
                }
                stage.environment.environment.extend(assignments);
            }
            "RUN" | "COPY" | "ADD" if rest.contains("<<") => return Err(invalid()),
            "ONBUILD" => return Err(invalid()),
            _ => {}
        }
    }
    let stage = if let Some(selector) = stage_selector {
        stages
            .into_iter()
            .enumerate()
            .find(|(index, stage)| {
                stage
                    .alias
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(selector))
                    || selector.parse::<usize>() == Ok(*index)
            })
            .map(|(_, stage)| stage)
    } else {
        stages.pop()
    };
    stage
        .map(|stage| stage.environment)
        .ok_or(DockerfileError::StageNotFound)
}

#[derive(Clone, Copy)]
struct PhysicalLine<'a> {
    text: &'a str,
    offset: usize,
    number: u32,
}

fn continuation(line: &str) -> Option<&str> {
    let trimmed = line.trim_end_matches([' ', '\t']);
    if trimmed.ends_with("\\\\") {
        None
    } else {
        trimmed.strip_suffix('\\')
    }
}

fn spanning_token(
    path: &RelativePath,
    segments: &[(usize, PhysicalLine<'_>)],
    start: usize,
    end: usize,
) -> Option<SourceSpan> {
    let part = |byte| {
        let index = segments
            .partition_point(|(start, _)| *start <= byte)
            .checked_sub(1)?;
        let (start, line) = segments[index];
        Some((line, byte - start))
    };
    let (first, from) = part(start)?;
    let (last, through) = part(end.checked_sub(1)?)?;
    SourceSpan::new(
        path.as_str(),
        (first.offset + from) as u64,
        (last.offset + through + 1) as u64,
        first.number,
        first.text.get(..from)?.chars().count() as u32 + 1,
    )
    .ok()
}

fn lex_words(input: &str) -> Option<Vec<std::ops::Range<usize>>> {
    let mut result = Vec::new();
    let mut start = None;
    let mut quote = None;
    let mut escaped = false;
    for (index, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch.is_whitespace() && quote.is_none() {
            if let Some(start) = start.take() {
                result.push(start..index);
            }
            continue;
        }
        start.get_or_insert(index);
        match (quote, ch) {
            (Some(current), ch) if current == ch => quote = None,
            (None, '\'' | '"') => quote = Some(ch),
            (None | Some('"'), '\\') => escaped = true,
            _ => {}
        }
    }
    if escaped || quote.is_some() {
        return None;
    }
    if let Some(start) = start {
        result.push(start..input.len());
    }
    Some(result)
}

fn evaluate(raw: &str, stage: &Stage, remaining: usize) -> ConfigValue {
    if let Some(value) = raw
        .strip_prefix('\'')
        .and_then(|body| body.strip_suffix('\''))
    {
        if !value.contains('\'') {
            return string(value);
        }
        return unsupported();
    }
    let quoted = raw
        .strip_prefix('"')
        .and_then(|body| body.strip_suffix('"'));
    let mut input = quoted.unwrap_or(raw).chars().peekable();
    let mut expression = String::new();
    while let Some(ch) = input.next() {
        match ch {
            '\\' => {
                let Some(escaped) = input.next() else {
                    return unsupported();
                };
                if escaped == '$' {
                    expression.push_str("$$");
                } else {
                    if quoted.is_some() && !matches!(escaped, '"' | '\\') {
                        expression.push('\\');
                    }
                    expression.push(escaped);
                }
            }
            '$' if !input
                .peek()
                .is_some_and(|next| *next == '{' || *next == '_' || next.is_ascii_alphabetic()) =>
            {
                return unsupported();
            }
            '"' => return unsupported(),
            '\'' if quoted.is_none() => return unsupported(),
            other => expression.push(other),
        }
    }
    let unknown = unavailable();
    let lookup = |name: &str| {
        if let Some(binding) = stage.environment.environment.get(name) {
            Some(&binding.value)
        } else if !stage.environment.base_environment_complete {
            Some(&unknown)
        } else {
            stage
                .arguments
                .get(name)
                .or_else(|| matches!(name, "PATH").then_some(&unknown))
        }
    };
    match interpolate_dockerfile(&expression, &lookup, remaining) {
        Ok(value) => value,
        Err(ComposeInterpolationError::Limit) => ConfigValue::Unknown {
            reason: UnknownReason::Limit,
        },
        Err(ComposeInterpolationError::Required(_)) => unavailable(),
        Err(ComposeInterpolationError::Syntax) => unsupported(),
    }
}

fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn unavailable() -> ConfigValue {
    ConfigValue::Unknown {
        reason: UnknownReason::Unavailable,
    }
}

fn unsupported() -> ConfigValue {
    ConfigValue::Unknown {
        reason: UnknownReason::Unsupported,
    }
}

fn string(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.to_owned()),
    }
}

fn charge(value: &ConfigValue, remaining: &mut usize) -> Result<(), DockerfileError> {
    if let ConfigValue::Known {
        value: Scalar::String(text),
    } = value
    {
        *remaining = remaining
            .checked_sub(text.len())
            .ok_or(DockerfileError::Limit)?;
    }
    Ok(())
}
