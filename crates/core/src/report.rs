use crate::{
    ConfigValue, KeyId, Scalar, ScopeKind, WorkspaceFileKind, WorkspaceIssue, WorkspaceScan,
};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write};

#[derive(Debug, Serialize)]
pub struct Coverage<'a> {
    pub schema_version: &'static str,
    pub analysis_id: &'a str,
    pub scenario_id: &'a str,
    pub files: BTreeMap<WorkspaceFileKind, usize>,
    pub values: ValueCoverage,
    pub issues: &'a [WorkspaceIssue],
    pub observed_test_coverage: Option<usize>,
}

#[derive(Debug, Default, Serialize)]
pub struct ValueCoverage {
    pub known: usize,
    pub missing: usize,
    pub null: usize,
    pub unknown: usize,
    pub conflict: usize,
    pub redacted: usize,
}

#[derive(Serialize)]
pub struct AnalysisReport<'a> {
    pub schema_version: &'static str,
    pub analysis: &'a WorkspaceScan,
    pub coverage: Coverage<'a>,
}

impl<'a> AnalysisReport<'a> {
    pub fn new(analysis: &'a WorkspaceScan) -> Self {
        Self {
            schema_version: "configwitness-report/1",
            analysis,
            coverage: coverage(analysis),
        }
    }

    pub fn html(&self) -> String {
        let mut page = String::from(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
             <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\
             <title>ConfigWitness analysis</title><style>body{font:16px system-ui;max-width:72rem;margin:2rem auto;padding:0 1rem;\
             color:#17253a;background:#f8fafc}table{border-collapse:collapse;width:100%;background:white}td,th{border-bottom:1px solid #d5dee8;\
             padding:.65rem;text-align:left;overflow-wrap:anywhere}code{overflow-wrap:anywhere}th{background:#eaf0f7}</style>\
             <main><h1>ConfigWitness analysis</h1>",
        );
        let _ = write!(
            page,
            "<p>Scenario <code>{}</code></p><p>Analysis <code>{}</code></p>",
            html(self.analysis.scenario_id.as_str()),
            html(self.analysis.analysis_id.as_str())
        );
        let counts = &self.coverage.values;
        let _ = write!(
            page,
            "<p>{} files, {} known values, {} unknown values, {} redacted values.</p>",
            self.analysis.files.len(),
            counts.known,
            counts.unknown,
            counts.redacted
        );
        page.push_str("<h2>Findings</h2><table><thead><tr><th>Rule</th><th>Status</th><th>Severity</th><th>Keys</th><th>Source</th></tr></thead><tbody>");
        for finding in &self.analysis.findings {
            let keys = finding
                .keys
                .iter()
                .map(key_label)
                .collect::<Vec<_>>()
                .join(", ");
            let _ = write!(
                page,
                "<tr><td>{:?} {}</td><td>{}</td><td>{}</td><td><code>{}</code></td><td>",
                finding.rule,
                html(finding.rule_id.as_str()),
                html(&wire_name(&finding.status)),
                html(&wire_name(&finding.severity)),
                html(&keys)
            );
            for source in &finding.sources {
                let _ = write!(
                    page,
                    "<div><code>{}</code> line {}</div>",
                    html(source.path.as_str()),
                    source.line_column().0
                );
            }
            page.push_str("</td></tr>");
        }
        page.push_str("</tbody></table><h2>Coverage issues</h2><ul>");
        for issue in self.coverage.issues {
            let _ = write!(
                page,
                "<li>{} {}</li>",
                html(&wire_name(&issue.kind)),
                html(issue.path.as_ref().map_or("", |path| path.as_str()))
            );
        }
        page.push_str("</ul><p>Observed test coverage: unknown.</p></main></html>");
        page
    }

    pub fn markdown(&self) -> String {
        let counts = &self.coverage.values;
        let mut content = format!(
            "# ConfigWitness analysis\n\nScenario {}\n\nAnalysis {}\n\n{} files, {} known values, {} unknown values, {} redacted values.\n\n## Findings\n\n",
            markdown(&self.analysis.scenario_id),
            markdown(&self.analysis.analysis_id),
            self.analysis.files.len(),
            counts.known,
            counts.unknown,
            counts.redacted,
        );
        for finding in &self.analysis.findings {
            let _ = writeln!(
                content,
                "- {:?} {} · {} · {} · {}",
                finding.rule,
                markdown(&finding.rule_id),
                wire_name(&finding.status),
                wire_name(&finding.severity),
                markdown(
                    &finding
                        .keys
                        .iter()
                        .map(key_label)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            );
            for source in &finding.sources {
                let _ = writeln!(
                    content,
                    "  - {} line {}",
                    markdown(source.path.as_str()),
                    source.line_column().0
                );
            }
        }
        content.push_str("\n## Coverage issues\n\n");
        for issue in self.coverage.issues {
            let _ = writeln!(
                content,
                "- {} {}",
                wire_name(&issue.kind),
                markdown(issue.path.as_ref().map_or("", |path| path.as_str()))
            );
        }
        content.push_str("\nObserved test coverage is unknown.\n");
        content
    }
}

/// The serialized name of a unit enum value, as it appears in JSON output.
pub fn wire_name<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned())
}

/// The scope name accepted by `--scope`, such as `host-interpolation`.
pub fn scope_label(scope: ScopeKind) -> &'static str {
    match scope {
        ScopeKind::Project => "project",
        ScopeKind::HostInterpolation => "host-interpolation",
        ScopeKind::Service => "service",
        ScopeKind::ContainerRuntime => "container-runtime",
        ScopeKind::Process => "process",
        ScopeKind::AppSettings => "app-settings",
        ScopeKind::Function => "function",
    }
}

/// A key as `scope:owner NAME`.
pub fn key_label(key: &KeyId) -> String {
    format!("{}:{} {}", scope_label(key.scope), key.owner, key.name)
}

/// A value for people to read. Redacted values stay hidden.
pub fn value_label(value: &ConfigValue) -> String {
    match value {
        ConfigValue::Known {
            value: Scalar::String(text),
        } => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned()),
        ConfigValue::Known {
            value: Scalar::Integer(number),
        } => number.to_string(),
        ConfigValue::Known {
            value: Scalar::Boolean(flag),
        } => flag.to_string(),
        ConfigValue::Missing {} => "missing".to_owned(),
        ConfigValue::Null {} => "null".to_owned(),
        ConfigValue::Unknown { reason } => format!("unknown ({})", wire_name(reason)),
        ConfigValue::Conflict { definitions } => {
            format!("conflict ({} definitions)", definitions.len())
        }
        ConfigValue::Redacted {} => "redacted".to_owned(),
    }
}

pub fn coverage(scan: &WorkspaceScan) -> Coverage<'_> {
    let mut files = BTreeMap::<_, usize>::new();
    let mut values = ValueCoverage::default();
    for file in &scan.files {
        *files.entry(file.kind).or_default() += 1;
    }
    for value in &scan.values {
        match value.value {
            ConfigValue::Known { .. } => values.known += 1,
            ConfigValue::Missing {} => values.missing += 1,
            ConfigValue::Null {} => values.null += 1,
            ConfigValue::Unknown { .. } => values.unknown += 1,
            ConfigValue::Conflict { .. } => values.conflict += 1,
            ConfigValue::Redacted {} => values.redacted += 1,
        }
    }
    Coverage {
        schema_version: "configwitness-coverage/1",
        analysis_id: &scan.analysis_id,
        scenario_id: &scan.scenario_id,
        files,
        values,
        issues: &scan.issues,
        observed_test_coverage: None,
    }
}

fn html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn markdown(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_ascii_punctuation() || character.is_control() {
            let _ = write!(escaped, "&#{};", u32::from(character));
        } else {
            escaped.push(character);
        }
    }
    escaped
}
