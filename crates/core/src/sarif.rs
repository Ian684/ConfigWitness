use crate::{DiagnosticStatus, Finding, FindingTransition, RuleCode, Severity, WorkspaceIssue};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fmt::Write};

const SCHEMA: &str =
    "https://docs.oasis-open.org/sarif/sarif/v2.1.0/os/schemas/sarif-schema-2.1.0.json";

/// Emit SARIF using redacted findings only. Locations carry no source snippets.
pub fn sarif_report<'a>(
    findings: impl IntoIterator<Item = (&'a Finding, Option<FindingTransition>)>,
    issues: &[WorkspaceIssue],
) -> Value {
    let mut codes = BTreeSet::new();
    let results: Vec<_> = findings
        .into_iter()
        .map(|(finding, transition)| {
            codes.insert(finding.rule);
            let (kind, level) = match finding.status {
                DiagnosticStatus::ProvenInModel | DiagnosticStatus::RuntimeConfirmed => (
                    "fail",
                    match finding.severity {
                        Severity::Note => "note",
                        Severity::Warning => "warning",
                        Severity::Error => "error",
                    },
                ),
                DiagnosticStatus::Candidate => ("review", "none"),
                DiagnosticStatus::Inconclusive => ("open", "none"),
            };
            let locations: Vec<_> = finding
                .sources
                .iter()
                .take(16)
                .map(|source| {
                    let (line, column) = source.line_column();
                    let mut region = json!({ "startLine": line });
                    // A byte column cannot establish a SARIF Unicode column.
                    if column == 1 {
                        region["startColumn"] = json!(1);
                    }
                    json!({ "physicalLocation": {
                "artifactLocation": { "uri": percent_encode(source.path.as_str()) },
                "region": region,
            } })
                })
                .collect();
            let mut result = json!({
                "ruleId": format!("{:?}", finding.rule),
                "kind": kind,
                "level": level,
                "message": { "text": finding.message },
                "partialFingerprints": { "configwitness/v1": finding.fingerprint },
                "properties": { "diagnosticStatus": finding.status },
            });
            if !locations.is_empty() {
                result["locations"] = json!(locations);
            }
            if let Some(transition) = transition {
                match transition {
                    FindingTransition::New => result["baselineState"] = json!("new"),
                    FindingTransition::Persistent => result["baselineState"] = json!("unchanged"),
                    FindingTransition::Fixed | FindingTransition::CoverageInconclusive => {}
                }
            }
            result
        })
        .collect();
    let rules: Vec<_> = codes.into_iter().map(descriptor).collect();
    json!({
        "$schema": SCHEMA,
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "ConfigWitness",
                "version": env!("CARGO_PKG_VERSION"),
                "rules": rules
            }},
            "results": results,
            "properties": { "coverageIssues": issues.len() }
        }]
    })
}

fn descriptor(code: RuleCode) -> Value {
    json!({
        "id": format!("{code:?}"),
        "shortDescription": { "text": code.title() }
    })
}

fn percent_encode(path: &str) -> String {
    let mut output = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~') {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
    output
}
