//! Bounded reader for the JUnit XML subset that test runners emit.
//!
//! Only `testcase` elements and their direct `failure`, `error` and `skipped`
//! children are interpreted. Document type declarations are rejected, so no
//! entity can expand. Malformed nesting is an error rather than a partial read.

use crate::{Observation, ObservationOutcome, SourceSpan};
use serde::Serialize;
use std::collections::BTreeMap;

const MAX_DEPTH: usize = 64;
const MAX_CASES: usize = 4096;

/// What a JUnit report contributed to a coverage check.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct JunitSummary {
    pub testcases: usize,
    pub merged_duplicates: usize,
    pub unmapped: usize,
    pub unknown_outcomes: usize,
}

struct Case {
    id: String,
    start: usize,
    line: u32,
    column: u32,
    failed: bool,
    skipped: bool,
    xfail: bool,
}

pub(crate) struct JunitReport {
    pub observations: Vec<Observation>,
    pub summary: JunitSummary,
}

pub(crate) fn read(
    text: &str,
    path: &str,
    valid_id: fn(&str) -> bool,
) -> Result<JunitReport, &'static str> {
    const MALFORMED: &str = "The JUnit report is not well-formed XML.";
    let lower = text.to_ascii_lowercase();
    if lower.contains("<!doctype") || lower.contains("<!entity") {
        return Err("JUnit reports with document type declarations are not accepted.");
    }
    let bytes = text.as_bytes();
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<Case> = None;
    let mut found: BTreeMap<String, Observation> = BTreeMap::new();
    let mut order = Vec::new();
    let mut summary = JunitSummary::default();
    let mut index = 0;
    while let Some(offset) = text[index..].find('<') {
        let start = index + offset;
        let rest = &text[start..];
        if let Some(body) = rest.strip_prefix("<?") {
            index = start + 2 + body.find("?>").ok_or(MALFORMED)? + 2;
            continue;
        }
        if let Some(body) = rest.strip_prefix("<!--") {
            index = start + 4 + body.find("-->").ok_or(MALFORMED)? + 3;
            continue;
        }
        if let Some(body) = rest.strip_prefix("<![CDATA[") {
            index = start + 9 + body.find("]]>").ok_or(MALFORMED)? + 3;
            continue;
        }
        if rest.starts_with("<!") {
            return Err(MALFORMED);
        }
        let end = start + tag_end(&bytes[start..]).ok_or(MALFORMED)?;
        let inner = &text[start + 1..end];
        index = end + 1;
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim_end();
            if stack.pop().as_deref() != Some(name) {
                return Err(MALFORMED);
            }
            if name == "testcase" && stack.iter().all(|item| item != "testcase") {
                let case = current.take().ok_or(MALFORMED)?;
                record(
                    case,
                    index,
                    path,
                    valid_id,
                    &mut found,
                    &mut order,
                    &mut summary,
                )?;
            }
            continue;
        }
        let closed = inner.ends_with('/');
        let inner = inner.strip_suffix('/').unwrap_or(inner);
        let (name, attributes) = split_name(inner).ok_or(MALFORMED)?;
        let attributes = parse_attributes(attributes).ok_or(MALFORMED)?;
        let parent_is_case = stack.last().is_some_and(|item| item == "testcase");
        match name {
            "testcase" if current.is_none() => {
                summary.testcases += 1;
                if summary.testcases > MAX_CASES {
                    return Err("The JUnit report has too many test cases.");
                }
                let test = attributes.get("name").map(String::as_str).unwrap_or("");
                let class = attributes
                    .get("classname")
                    .map(String::as_str)
                    .unwrap_or("");
                let id = if class.is_empty() {
                    test.to_owned()
                } else {
                    format!("{class}.{test}")
                };
                let (line, column) = position(bytes, start);
                current = Some(Case {
                    id,
                    start,
                    line,
                    column,
                    failed: false,
                    skipped: false,
                    xfail: false,
                });
            }
            "testcase" => return Err(MALFORMED),
            "failure" | "error" if parent_is_case => {
                if let Some(case) = current.as_mut() {
                    case.failed = true;
                }
            }
            "skipped" if parent_is_case => {
                if let Some(case) = current.as_mut() {
                    case.skipped = true;
                    case.xfail |= attributes
                        .get("type")
                        .is_some_and(|kind| kind == "pytest.xfail");
                }
            }
            _ => {}
        }
        if closed {
            if name == "testcase" {
                let case = current.take().ok_or(MALFORMED)?;
                record(
                    case,
                    index,
                    path,
                    valid_id,
                    &mut found,
                    &mut order,
                    &mut summary,
                )?;
            }
        } else {
            stack.push(name.to_owned());
            if stack.len() > MAX_DEPTH {
                return Err("The JUnit report is nested too deeply.");
            }
        }
    }
    if !stack.is_empty() || current.is_some() {
        return Err(MALFORMED);
    }
    let observations = order
        .into_iter()
        .filter_map(|id| found.remove(&id))
        .collect();
    Ok(JunitReport {
        observations,
        summary,
    })
}

fn record(
    case: Case,
    end: usize,
    path: &str,
    valid_id: fn(&str) -> bool,
    found: &mut BTreeMap<String, Observation>,
    order: &mut Vec<String>,
    summary: &mut JunitSummary,
) -> Result<(), &'static str> {
    if !valid_id(&case.id) {
        summary.unmapped += 1;
        return Ok(());
    }
    let outcome = if case.failed {
        ObservationOutcome::Failed
    } else if case.xfail {
        summary.unknown_outcomes += 1;
        ObservationOutcome::Unknown
    } else if case.skipped {
        ObservationOutcome::Skipped
    } else {
        ObservationOutcome::Passed
    };
    let source = SourceSpan::new(path, case.start as u64, end as u64, case.line, case.column)
        .map_err(|_| "The JUnit report path is not portable.")?;
    match found.get_mut(&case.id) {
        Some(existing) => {
            summary.merged_duplicates += 1;
            if rank(outcome) > rank(existing.outcome) {
                existing.outcome = outcome;
                existing.source = Some(source);
            }
        }
        None => {
            order.push(case.id.clone());
            found.insert(
                case.id.clone(),
                Observation {
                    id: case.id,
                    outcome,
                    source: Some(source),
                },
            );
        }
    }
    Ok(())
}

/// Executed runs dominate, then unknown, then skipped.
fn rank(outcome: ObservationOutcome) -> u8 {
    match outcome {
        ObservationOutcome::Skipped => 0,
        ObservationOutcome::Unknown => 1,
        ObservationOutcome::Passed | ObservationOutcome::Failed => 2,
    }
}

fn tag_end(bytes: &[u8]) -> Option<usize> {
    let mut quote = None;
    for (offset, byte) in bytes.iter().enumerate().skip(1) {
        match (quote, byte) {
            (None, b'"' | b'\'') => quote = Some(*byte),
            (Some(open), _) if *byte == open => quote = None,
            (None, b'>') => return Some(offset),
            (None, b'<') => return None,
            _ => {}
        }
    }
    None
}

fn split_name(inner: &str) -> Option<(&str, &str)> {
    let split = inner
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(inner.len());
    let name = &inner[..split];
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'));
    valid.then_some((name, &inner[split..]))
}

fn parse_attributes(mut text: &str) -> Option<BTreeMap<String, String>> {
    let mut attributes = BTreeMap::new();
    loop {
        text = text.trim_start();
        if text.is_empty() {
            return Some(attributes);
        }
        let equals = text.find('=')?;
        let name = text[..equals].trim_end();
        if name.is_empty() || name.contains(|c: char| c.is_ascii_whitespace()) {
            return None;
        }
        let value = text[equals + 1..].trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let close = value[1..].find(quote)? + 1;
        let decoded = decode(&value[1..close])?;
        if attributes.insert(name.to_owned(), decoded).is_some() {
            return None;
        }
        text = &value[close + 1..];
    }
}

fn decode(raw: &str) -> Option<String> {
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        output.push_str(&rest[..at]);
        let semicolon = rest[at..].find(';')? + at;
        let entity = &rest[at + 1..semicolon];
        let character = match entity {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = entity.strip_prefix('#')?;
                let value = match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(value)?
            }
        };
        output.push(character);
        rest = &rest[semicolon + 1..];
    }
    if rest.contains('<') {
        return None;
    }
    output.push_str(rest);
    Some(output)
}

fn position(bytes: &[u8], offset: usize) -> (u32, u32) {
    let before = &bytes[..offset];
    let line = before.iter().filter(|byte| **byte == b'\n').count() + 1;
    let column = offset
        - before
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |at| at + 1)
        + 1;
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(column).unwrap_or(u32::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 96
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    }

    fn outcomes(text: &str) -> Vec<(String, ObservationOutcome)> {
        read(text, "junit.xml", valid)
            .unwrap()
            .observations
            .into_iter()
            .map(|item| (item.id, item.outcome))
            .collect()
    }

    #[test]
    fn maps_children_to_outcomes_and_spans() {
        let text = "<?xml version=\"1.0\"?>\n<testsuites><testsuite name=\"s\">\n\
            <testcase classname=\"tests.a\" name=\"ok\" time=\"0.1\"/>\n\
            <testcase classname=\"tests.a\" name=\"bad\"><failure message=\"x &lt; y\">trace</failure></testcase>\n\
            <testcase classname=\"tests.a\" name=\"err\"><error/></testcase>\n\
            <testcase classname=\"tests.a\" name=\"skip\"><skipped message=\"no\"/></testcase>\n\
            <testcase classname=\"tests.a\" name=\"xf\"><skipped type=\"pytest.xfail\"/></testcase>\n\
            </testsuite></testsuites>\n";
        let report = read(text, "reports/junit.xml", valid).unwrap();
        let first = report.observations[0].source.clone().unwrap();
        assert_eq!(first.line_column().0, 3);
        let bytes = first.bytes();
        assert_eq!(
            &text[bytes.start as usize..bytes.end as usize],
            "<testcase classname=\"tests.a\" name=\"ok\" time=\"0.1\"/>"
        );
        assert_eq!(
            outcomes(text),
            [
                ("tests.a.ok".into(), ObservationOutcome::Passed),
                ("tests.a.bad".into(), ObservationOutcome::Failed),
                ("tests.a.err".into(), ObservationOutcome::Failed),
                ("tests.a.skip".into(), ObservationOutcome::Skipped),
                ("tests.a.xf".into(), ObservationOutcome::Unknown),
            ]
        );
        assert_eq!(report.summary.unknown_outcomes, 1);
    }

    #[test]
    fn executed_duplicates_win_and_invalid_ids_are_counted() {
        let text = "<testsuite><testcase name=\"t\"><skipped/></testcase>\
            <testcase name=\"t\"/><testcase name=\"t[1]\"/></testsuite>";
        let report = read(text, "junit.xml", valid).unwrap();
        assert_eq!(report.summary.merged_duplicates, 1);
        assert_eq!(report.summary.unmapped, 1);
        assert_eq!(outcomes(text), [("t".into(), ObservationOutcome::Passed)]);
    }

    #[test]
    fn nested_skip_outside_a_testcase_is_ignored() {
        let text =
            "<testsuite><properties><skipped/></properties><testcase name=\"t\"/></testsuite>";
        assert_eq!(outcomes(text), [("t".into(), ObservationOutcome::Passed)]);
    }

    #[test]
    fn rejects_declarations_and_malformed_input() {
        for text in [
            "<!DOCTYPE x [<!ENTITY a \"b\">]><testsuite/>",
            "<testsuite><testcase name=\"t\"></testsuite>",
            "<testsuite><testcase name=\"t\"/>",
            "<testsuite><testcase name=\"t\" name=\"u\"/></testsuite>",
            "<testsuite><testcase name=\"&bogus;\"/></testsuite>",
            "<testsuite><testcase name=\"t\"><testcase name=\"u\"/></testcase></testsuite>",
            "<testsuite><!-- open",
        ] {
            assert!(read(text, "junit.xml", valid).is_err(), "{text}");
        }
    }
}
