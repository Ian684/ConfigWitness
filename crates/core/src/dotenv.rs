use crate::compose::interpolate_with_lookup;
use crate::{
    ComposeInterpolationError, ConfigValue, RelativePath, Scalar, SourceSpan, UnknownReason,
};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

const HARD_INPUT_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct DotenvBinding {
    pub key: String,
    pub value: ConfigValue,
    pub source: SourceSpan,
}

#[derive(Debug, Default, Serialize)]
pub struct DotenvDocument {
    pub bindings: Vec<DotenvBinding>,
    pub issues: Vec<SourceSpan>,
}

/// Parse the python-dotenv 1.1.1 file-order interpolation subset.
/// The external environment is explicitly empty.
pub fn parse_python_dotenv(
    input: &str,
    path: &RelativePath,
    sensitive_keys: &BTreeSet<String>,
    max_bytes: usize,
) -> Result<DotenvDocument, &'static str> {
    parse_dotenv(input, path, sensitive_keys, max_bytes, Dialect::Python).map(|(doc, _, _)| doc)
}

/// Parse the Compose v2.40.3 dotenv subset using an explicit inherited lookup.
/// An undefined bare declaration has no effect on earlier values.
pub fn parse_compose_dotenv(
    input: &str,
    path: &RelativePath,
    inherited: &BTreeMap<String, ConfigValue>,
    sensitive_keys: &BTreeSet<String>,
    max_bytes: usize,
) -> Result<DotenvDocument, &'static str> {
    parse_compose_dotenv_lookup(
        input,
        path,
        &|name| inherited.get(name),
        &|_| None,
        sensitive_keys,
        max_bytes,
    )
    .map(|(doc, _, _)| doc)
}

type Lookup<'a> = dyn Fn(&str) -> Option<&'a ConfigValue> + 'a;
pub(crate) type ParsedDotenv = (
    DotenvDocument,
    Option<(String, SourceSpan)>,
    Vec<BTreeSet<DotenvInput>>,
);

#[derive(Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum DotenvInput {
    Inherited(String),
    Previous(usize),
    Earlier(String),
}

pub(crate) fn parse_compose_dotenv_lookup<'a>(
    input: &str,
    path: &RelativePath,
    inherited: &'a Lookup<'a>,
    earlier: &'a Lookup<'a>,
    sensitive_keys: &BTreeSet<String>,
    max_bytes: usize,
) -> Result<ParsedDotenv, &'static str> {
    parse_dotenv(
        input,
        path,
        sensitive_keys,
        max_bytes,
        Dialect::Compose { inherited, earlier },
    )
}

#[derive(Clone, Copy)]
enum Dialect<'a> {
    Python,
    Compose {
        inherited: &'a Lookup<'a>,
        earlier: &'a Lookup<'a>,
    },
}

fn parse_dotenv(
    input: &str,
    path: &RelativePath,
    sensitive_keys: &BTreeSet<String>,
    max_bytes: usize,
    dialect: Dialect<'_>,
) -> Result<ParsedDotenv, &'static str> {
    let budget = max_bytes.min(HARD_INPUT_LIMIT);
    if input.len() > budget {
        return Err("dotenv exceeds the byte limit");
    }
    let mut document = DotenvDocument::default();
    let mut first_required_input = None;
    let mut inputs = Vec::new();
    let mut previous = BTreeMap::<String, usize>::new();
    let compose = matches!(dialect, Dialect::Compose { .. });
    let mut position =
        usize::from(compose && input.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let mut line = 1;
    let mut remaining_output = budget;
    let redacted = ConfigValue::Redacted {};

    while position < input.len() {
        let rest = &input[position..];
        let physical_end = line_end(rest);
        let first_line = &rest[..physical_end];
        let start = first_line.len() - trim_horizontal(first_line).len();
        let content = &rest[start..];
        if start == physical_end || content.starts_with('#') {
            position += complete_line(rest);
            line += 1;
            continue;
        }

        let parsed = parse_binding(content, compose);
        let consumed = start + parsed.end;
        let end = position + consumed;
        let source = SourceSpan::new(
            path.as_str(),
            (position + start) as u64,
            end as u64,
            line,
            (first_line[..start].chars().count() + 1) as u32,
        )?;
        if let Some((key, literal)) = parsed.binding {
            let consulted = RefCell::new(BTreeSet::new());
            let private = sensitive_keys.contains(key) || looks_sensitive(key);
            let value = match (dialect, literal) {
                (Dialect::Python, _) if private => ConfigValue::Redacted {},
                (Dialect::Python, None) => ConfigValue::Null {},
                (Dialect::Python, Some(text)) => {
                    interpolate(&text, &previous, &document.bindings, &mut remaining_output)
                }
                (Dialect::Compose { inherited, .. }, None) => match inherited(key) {
                    None | Some(ConfigValue::Missing {}) => ConfigValue::Missing {},
                    Some(value) => {
                        consulted
                            .borrow_mut()
                            .insert(DotenvInput::Inherited(key.to_owned()));
                        match value {
                            _ if private => ConfigValue::Redacted {},
                            ConfigValue::Known {
                                value: Scalar::String(text),
                            } => bounded_string(text, &mut remaining_output),
                            other => other.clone(),
                        }
                    }
                },
                (Dialect::Compose { inherited, earlier }, Some(text)) => {
                    let lookup = |name: &str, _, contributes: bool| {
                        inherited(name)
                            .inspect(|_| {
                                if contributes {
                                    consulted
                                        .borrow_mut()
                                        .insert(DotenvInput::Inherited(name.to_owned()));
                                }
                            })
                            .or_else(|| {
                                previous.get(name).map(|idx| {
                                    if contributes {
                                        consulted.borrow_mut().insert(DotenvInput::Previous(*idx));
                                    }
                                    &document.bindings[*idx].value
                                })
                            })
                            .or_else(|| {
                                earlier(name).inspect(|_| {
                                    if contributes {
                                        consulted
                                            .borrow_mut()
                                            .insert(DotenvInput::Earlier(name.to_owned()));
                                    }
                                })
                            })
                            .map(|value| {
                                if (sensitive_keys.contains(name) || looks_sensitive(name))
                                    && !matches!(
                                        value,
                                        ConfigValue::Missing {} | ConfigValue::Null {}
                                    )
                                {
                                    &redacted
                                } else {
                                    value
                                }
                            })
                    };
                    let evaluated = if parsed.single_quoted {
                        Ok(ConfigValue::Known {
                            value: Scalar::String(text),
                        })
                    } else {
                        interpolate_with_lookup(&text, &lookup, remaining_output)
                    };
                    match evaluated {
                        Ok(_) if private => ConfigValue::Redacted {},
                        Ok(ConfigValue::Known {
                            value: Scalar::String(text),
                        }) => bounded_string(&text, &mut remaining_output),
                        Ok(other) => other,
                        Err(ComposeInterpolationError::Limit) => limit_value(),
                        Err(ComposeInterpolationError::Required(name)) => {
                            if document.issues.is_empty() {
                                first_required_input = Some((name, source.clone()));
                            }
                            document.issues.push(source.clone());
                            ConfigValue::Unknown {
                                reason: UnknownReason::Unavailable,
                            }
                        }
                        Err(ComposeInterpolationError::Syntax) => {
                            document.issues.push(source.clone());
                            ConfigValue::Unknown {
                                reason: UnknownReason::Unsupported,
                            }
                        }
                    }
                }
            };
            if !matches!(value, ConfigValue::Missing {}) {
                previous.insert(key.to_owned(), document.bindings.len());
            }
            document.bindings.push(DotenvBinding {
                key: key.to_owned(),
                value,
                source,
            });
            if compose {
                inputs.push(consulted.into_inner());
            }
        } else {
            document.issues.push(source);
        }

        let next = end + complete_line(&input[end..]);
        line += input[position..next]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count() as u32;
        position = next;
    }
    Ok((document, first_required_input, inputs))
}

struct Parsed<'a> {
    binding: Option<(&'a str, Option<String>)>,
    end: usize,
    single_quoted: bool,
}

fn parse_binding(input: &str, compose: bool) -> Parsed<'_> {
    let physical = &input[..line_end(input)];
    let prefix = physical
        .strip_prefix("export")
        .filter(|tail| tail.starts_with([' ', '\t']))
        .map_or(physical, trim_horizontal);
    let invalid = Parsed {
        binding: None,
        end: physical.len(),
        single_quoted: false,
    };
    let Some((key, after_key)) = parse_key(prefix, compose) else {
        return invalid;
    };
    let assignment = trim_horizontal(after_key);
    let Some(raw) = assignment.strip_prefix(|ch| ch == '=' || compose && ch == ':') else {
        return if is_comment_or_empty(assignment) {
            Parsed {
                binding: Some((key, None)),
                end: physical.len(),
                single_quoted: false,
            }
        } else {
            invalid
        };
    };
    let value_prefix = trim_horizontal(raw);
    let offset = physical.len() - value_prefix.len();
    let value = &input[offset..];
    if let Some(quote @ ('\'' | '"')) = value.chars().next() {
        let Some((text, closing)) = quoted(&value[1..], quote, compose) else {
            return Parsed {
                binding: None,
                end: input.len(),
                single_quoted: false,
            };
        };
        let tail = &value[closing + 2..];
        let remainder = &tail[..line_end(tail)];
        return Parsed {
            binding: is_comment_or_empty(remainder).then_some((key, Some(text))),
            end: offset + closing + 2 + remainder.len(),
            single_quoted: quote == '\'',
        };
    }
    let mut end = value_prefix.len();
    for (idx, ch) in value_prefix.char_indices() {
        if ch == '#'
            && value_prefix[..idx].ends_with(|ch: char| {
                if compose {
                    ch == ' '
                } else {
                    ch.is_whitespace()
                }
            })
        {
            end = idx;
            break;
        }
    }
    Parsed {
        binding: Some((key, Some(value_prefix[..end].trim_end().to_owned()))),
        end: physical.len(),
        single_quoted: false,
    }
}

fn parse_key(text: &str, compose: bool) -> Option<(&str, &str)> {
    if !compose && let Some(quoted) = text.strip_prefix('\'') {
        let (key, _) = quoted.split_once('\'')?;
        let tail = &quoted[key.len() + 1..];
        return (!key.is_empty()).then_some((key, tail));
    }
    let end = text
        .find(|ch: char| ch == '=' || ch == '#' || ch.is_whitespace() || compose && ch == ':')
        .unwrap_or(text.len());
    let (key, tail) = text.split_at(end);
    if key.is_empty()
        || compose
            && !key
                .chars()
                .all(|ch| ch.is_alphanumeric() || "_-.[]".contains(ch))
    {
        return None;
    }
    Some((key, tail))
}

fn quoted(text: &str, quote: char, compose: bool) -> Option<(String, usize)> {
    let mut chars = text.char_indices();
    let mut decoded = String::new();
    while let Some((position, ch)) = chars.next() {
        if ch == quote {
            return Some((decoded, position));
        }
        if ch != '\\' {
            decoded.push(ch);
            continue;
        }
        let (_, next) = chars.next()?;
        if compose {
            if quote == '"' && next == '$' {
                decoded.push_str("$$");
                continue;
            }
            if quote == '"' && next == '0' {
                return None;
            }
            if (quote == '\'' && next != quote) || (quote == '"' && next == '\'') {
                decoded.push('\\');
                decoded.push(next);
                continue;
            }
        }
        match (quote, next) {
            (_, '\\') | (_, '\'') | ('"', '"') => decoded.push(next),
            ('"', 'a') => decoded.push('\u{7}'),
            ('"', 'b') => decoded.push('\u{8}'),
            ('"', 'f') => decoded.push('\u{c}'),
            ('"', 'n') => decoded.push('\n'),
            ('"', 'r') => decoded.push('\r'),
            ('"', 't') => decoded.push('\t'),
            ('"', 'v') => decoded.push('\u{b}'),
            _ => {
                decoded.push('\\');
                decoded.push(next);
            }
        }
    }
    None
}

fn interpolate(
    text: &str,
    previous: &BTreeMap<String, usize>,
    bindings: &[DotenvBinding],
    remaining: &mut usize,
) -> ConfigValue {
    let mut result = String::new();
    let mut rest = text;
    while let Some((literal, expression)) = rest.split_once("${") {
        if !push_bounded(&mut result, literal, *remaining) {
            return limit_value();
        }
        let Some((variable, tail)) = expression.split_once('}') else {
            rest = &rest[literal.len()..];
            break;
        };
        let (name, fallback) = variable.split_once(":-").unwrap_or((variable, ""));
        if name.contains(':') || name.contains('{') || fallback.contains("${") {
            return ConfigValue::Unknown {
                reason: UnknownReason::Unsupported,
            };
        }
        let replacement = match previous.get(name).map(|idx| &bindings[*idx].value) {
            Some(ConfigValue::Known {
                value: Scalar::String(value),
            }) => value,
            Some(ConfigValue::Null {}) => "",
            Some(value) => return value.clone(),
            None => fallback,
        };
        if !push_bounded(&mut result, replacement, *remaining) {
            return limit_value();
        }
        rest = tail;
    }
    if !push_bounded(&mut result, rest, *remaining) {
        return limit_value();
    }
    *remaining -= result.len();
    ConfigValue::Known {
        value: Scalar::String(result),
    }
}

fn push_bounded(output: &mut String, input: &str, limit: usize) -> bool {
    if input.len() > limit.saturating_sub(output.len()) {
        return false;
    }
    output.push_str(input);
    true
}

fn limit_value() -> ConfigValue {
    ConfigValue::Unknown {
        reason: UnknownReason::Limit,
    }
}

fn bounded_string(text: &str, remaining: &mut usize) -> ConfigValue {
    let Some(next) = remaining.checked_sub(text.len()) else {
        return limit_value();
    };
    *remaining = next;
    ConfigValue::Known {
        value: Scalar::String(text.to_owned()),
    }
}

pub(crate) fn looks_sensitive(key: &str) -> bool {
    key.split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|word| {
            ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL"]
                .iter()
                .any(|sensitive| word.eq_ignore_ascii_case(sensitive))
        })
        || key.to_ascii_uppercase().ends_with("API_KEY")
}

fn trim_horizontal(text: &str) -> &str {
    text.trim_start_matches(|ch: char| ch != '\n' && ch != '\r' && ch.is_whitespace())
}

fn is_comment_or_empty(text: &str) -> bool {
    let stripped = trim_horizontal(text);
    stripped.is_empty() || stripped.starts_with('#')
}

fn line_end(text: &str) -> usize {
    let line = text.split_once('\n').map_or(text, |(line, _)| line);
    line.strip_suffix('\r').unwrap_or(line).len()
}

fn complete_line(text: &str) -> usize {
    text.find('\n').map_or(text.len(), |idx| idx + 1)
}
