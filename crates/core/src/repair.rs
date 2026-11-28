use crate::{
    CandidateStatus, ConfigValue, DiagnosticStatus, DomainBook, Finding, ImpactSlice, KeyId,
    RelativePath, Rule, Scalar, Scenario, ScopeKind, Severity, SliceDirection, Truth,
    WorkspaceError, WorkspaceScan,
    dotenv::looks_sensitive,
    workspace::{Inventory, check_cancel, inventory},
    workspace_scan::{scan_inventory_until, validate_scenario},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

pub struct RepairRequest<'a> {
    pub rules: &'a [Rule],
    pub rule_id: &'a str,
    pub domain: &'a DomainBook,
    pub allowed: &'a [RelativePath],
    pub max_candidates: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepairError {
    Input,
    Analysis,
    Cancelled,
    Stale,
    Write,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairStatus {
    Verified,
    AlreadySatisfied,
    Inconclusive,
    NoSafeCandidate,
}

#[derive(Debug, Serialize)]
pub struct RepairReport {
    pub schema_version: &'static str,
    pub scenario_id: String,
    pub base_analysis_id: String,
    pub rule_id: String,
    pub status: RepairStatus,
    pub considered: usize,
    pub rejected_protected: usize,
    pub incomplete: bool,
    pub candidates: Vec<RepairCandidate>,
}

#[derive(Debug, Serialize)]
pub struct RepairCandidate {
    pub id: String,
    pub patch: String,
    pub path: RelativePath,
    pub key: KeyId,
    pub cost: RepairCost,
    pub after_analysis_id: String,
    pub impact: ImpactSlice,
    pub new_findings: Vec<Finding>,
}

#[derive(Debug, Serialize)]
pub struct RepairCost {
    pub files: usize,
    pub keys: usize,
    pub weight: u32,
}

struct Edit<'a> {
    key: &'a KeyId,
    old_line: &'a str,
    value: &'a str,
    line: u32,
    range: std::ops::Range<usize>,
    weight: u32,
}

pub(crate) struct Prepared {
    pub(crate) source: String,
    pub(crate) path: RelativePath,
    pub(crate) edits: Vec<(String, std::ops::Range<usize>, String)>,
    pub(crate) eligible_for_backup: bool,
}

/// Search single-literal edits in the selected sample dotenv and parse each candidate again.
/// The caller must name the one editable path. No temporary or project files are written.
pub fn preview_repair(
    root: &Path,
    scenario: &Scenario,
    request: RepairRequest<'_>,
) -> Result<RepairReport, RepairError> {
    preview_repair_until(root, scenario, request, &|| false)
}

/// Search and reanalyze candidates until the caller requests cancellation.
pub fn preview_repair_until(
    root: &Path,
    scenario: &Scenario,
    request: RepairRequest<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<RepairReport, RepairError> {
    build_repair_until(root, scenario, request, stop).map(|(report, _)| report)
}

pub(crate) fn build_repair(
    root: &Path,
    scenario: &Scenario,
    request: RepairRequest<'_>,
) -> Result<(RepairReport, Option<Prepared>), RepairError> {
    build_repair_until(root, scenario, request, &|| false)
}

fn build_repair_until(
    root: &Path,
    scenario: &Scenario,
    request: RepairRequest<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<(RepairReport, Option<Prepared>), RepairError> {
    check_cancel(stop).map_err(analysis_error)?;
    validate_scenario(scenario).map_err(|_| RepairError::Input)?;
    request.domain.validate().map_err(|_| RepairError::Input)?;
    if scenario.revision.is_some()
        || request.allowed.is_empty()
        || request.allowed.len() > 16
        || !(1..=20).contains(&request.max_candidates)
        || !request.domain.baseline.is_empty()
        || request.rules.len() > 128
    {
        return Err(RepairError::Input);
    }
    let mut expression_budget = 4096;
    for expression in request
        .rules
        .iter()
        .flat_map(|rule| rule.when.iter().chain(std::iter::once(&rule.requires)))
    {
        expression
            .validate(0, &mut expression_budget)
            .map_err(|_| RepairError::Input)?;
    }
    let working = inventory(
        root,
        scenario.root.as_ref(),
        &scenario.compose_files,
        &scenario.env_files,
        &scenario.limits,
        stop,
    )
    .map_err(analysis_error)?;
    let before = analyze(working.clone(), scenario, request.rules, stop)?;
    let rule_id = before
        .findings
        .iter()
        .find(|finding| finding.fingerprint == request.rule_id)
        .map_or(request.rule_id, |finding| finding.rule_id.as_str());
    let rule = request
        .rules
        .iter()
        .find(|rule| rule.id == rule_id)
        .ok_or(RepairError::Input)?;
    let mut report = RepairReport {
        schema_version: "configwitness-repair/1",
        scenario_id: scenario.id.clone(),
        base_analysis_id: before.analysis_id.clone(),
        rule_id: rule.id.clone(),
        status: RepairStatus::NoSafeCandidate,
        considered: 0,
        rejected_protected: 0,
        incomplete: false,
        candidates: Vec::new(),
    };
    match rule.satisfied(&resolved(&before)) {
        Truth::True => {
            report.status = RepairStatus::AlreadySatisfied;
            return Ok((report, None));
        }
        Truth::Unknown => {
            report.status = RepairStatus::Inconclusive;
            return Ok((report, None));
        }
        Truth::False => {}
    }
    let Some(path) = before
        .example_environment
        .as_ref()
        .filter(|path| request.allowed.contains(path) && patch_path(path))
    else {
        return Ok((report, None));
    };
    let Some(file) = working.files.get(path) else {
        return Ok((report, None));
    };
    let edits = legal_edits(&before, request.domain, path, &file.text);
    let mut prepared_edits = Vec::new();
    let started = Instant::now();
    for edit in edits {
        check_cancel(stop).map_err(analysis_error)?;
        if report.candidates.len() == request.max_candidates {
            break;
        }
        if report.considered >= 64 || started.elapsed() >= Duration::from_secs(5) {
            report.incomplete = true;
            break;
        }
        report.considered += 1;
        let new_line = format!("{}={}", edit.key.name, edit.value);
        let mut next = working.clone();
        let target = next.files.get_mut(path).ok_or(RepairError::Analysis)?;
        target.text.replace_range(edit.range.clone(), &new_line);
        let after = analyze(next, scenario, request.rules, stop)?;
        let values = resolved(&after);
        if rule.satisfied(&values) != Truth::True || rule.applies(&values) != Truth::True {
            continue;
        }
        if request
            .rules
            .iter()
            .filter(|other| other.id != rule.id)
            .any(|other| other.satisfied(&values) != Truth::True)
            || request
                .domain
                .assumptions
                .iter()
                .any(|assumption| assumption.evaluate(&values) != Truth::True)
            || after.issues.iter().any(|later| {
                !before
                    .issues
                    .iter()
                    .any(|earlier| earlier.kind == later.kind && earlier.path == later.path)
            })
        {
            report.rejected_protected += 1;
            continue;
        }
        let target_value = ConfigValue::Known {
            value: Scalar::String(edit.value.to_owned()),
        };
        if values.get(edit.key) != Some(&target_value) {
            continue;
        }
        let impact = after
            .dependency_graph()
            .map_err(|_| RepairError::Analysis)?
            .slice(edit.key, SliceDirection::Forward)
            .map_err(|_| RepairError::Analysis)?;
        let patch_path = scenario
            .root
            .as_ref()
            .map_or_else(|| path.as_str().to_owned(), |root| format!("{root}/{path}"));
        if !patch_path.split('/').all(plain) {
            continue;
        }
        let patch = patch(&edit, &new_line, &file.text, &patch_path);
        let new_findings: Vec<_> = after
            .findings
            .into_iter()
            .filter(|finding| {
                !before.findings.iter().any(|prior| {
                    prior.fingerprint == finding.fingerprint && prior.status == finding.status
                })
            })
            .collect();
        if new_findings.iter().any(|finding| {
            finding.severity == Severity::Error && finding.status == DiagnosticStatus::ProvenInModel
        }) {
            report.rejected_protected += 1;
            continue;
        }
        let mut hash = Sha256::new();
        hash.update(report.base_analysis_id.as_bytes());
        hash.update(rule.id.as_bytes());
        hash.update(patch.as_bytes());
        hash.update(edit.weight.to_le_bytes());
        for protected in request.rules {
            hash.update(protected.id.as_bytes());
            hash.update(b"\0");
            for key in protected.keys() {
                hash.update(format!("{:?}\0{}\0{}\0", key.scope, key.owner, key.name));
            }
        }
        let id = format!("{:x}", hash.finalize());
        prepared_edits.push((id.clone(), edit.range, new_line));
        report.candidates.push(RepairCandidate {
            id,
            patch,
            key: edit.key.clone(),
            path: path.clone(),
            cost: RepairCost {
                files: 1,
                keys: 1,
                weight: edit.weight,
            },
            after_analysis_id: after.analysis_id,
            impact,
            new_findings,
        });
    }
    if !report.candidates.is_empty() {
        report.status = RepairStatus::Verified;
    }
    Ok((
        report,
        Some(Prepared {
            source: file.text.clone(),
            path: path.clone(),
            edits: prepared_edits,
            eligible_for_backup: file.text.lines().all(|line| {
                line.is_empty()
                    || line.split_once('=').is_some_and(|(name, value)| {
                        !name.is_empty() && plain(name) && plain(value) && !protected_name(name)
                    })
            }),
        }),
    ))
}

fn analyze(
    input: Inventory,
    scenario: &Scenario,
    rules: &[Rule],
    stop: &dyn Fn() -> bool,
) -> Result<WorkspaceScan, RepairError> {
    let mut report = scan_inventory_until(input, scenario, stop).map_err(analysis_error)?;
    report.add_rules(rules).map_err(|_| RepairError::Analysis)?;
    check_cancel(stop).map_err(analysis_error)?;
    Ok(report)
}

fn analysis_error(error: WorkspaceError) -> RepairError {
    match error {
        WorkspaceError::Cancelled => RepairError::Cancelled,
        _ => RepairError::Analysis,
    }
}

fn resolved(report: &WorkspaceScan) -> BTreeMap<KeyId, ConfigValue> {
    report
        .values
        .iter()
        .map(|value| (value.key.clone(), value.value.clone()))
        .collect()
}

fn plain(value: &str) -> bool {
    value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

fn patch_path(path: &RelativePath) -> bool {
    path.as_str().split('/').all(plain)
}

fn legal_edits<'a>(
    scan: &'a WorkspaceScan,
    domain: &'a DomainBook,
    path: &'a RelativePath,
    text: &'a str,
) -> Vec<Edit<'a>> {
    let resolved: BTreeMap<_, _> = scan
        .values
        .iter()
        .map(|value| (&value.key, value))
        .collect();
    let mut edits = Vec::new();
    for variable in &domain.variables {
        if variable.key.scope != ScopeKind::HostInterpolation
            || variable.key.owner != scan.scenario_id
            || !plain(&variable.key.name)
            || protected_name(&variable.key.name)
        {
            continue;
        }
        let Some(binding) = resolved.get(&variable.key) else {
            continue;
        };
        let ConfigValue::Known {
            value: Scalar::String(previous),
        } = &binding.value
        else {
            continue;
        };
        if !plain(previous) || binding.candidates.len() != 1 {
            continue;
        }
        let candidate = &binding.candidates[0];
        let source = &candidate.definition.source;
        let (line, column) = source.line_column();
        if &source.path != path || candidate.status != CandidateStatus::Selected || column != 1 {
            continue;
        }
        let offsets = source.bytes();
        let range = offsets.start as usize..offsets.end as usize;
        let Some(old_line) = text.get(range.clone()) else {
            continue;
        };
        if old_line != format!("{}={previous}", variable.key.name)
            || (range.start != 0 && text.as_bytes()[range.start - 1] != b'\n')
        {
            continue;
        }
        for value in &variable.values {
            if let ConfigValue::Known {
                value: Scalar::String(value),
            } = value
                && value != previous
                && plain(value)
            {
                edits.push(Edit {
                    key: &variable.key,
                    old_line,
                    value,
                    line,
                    range: range.clone(),
                    weight: variable.weight,
                });
            }
        }
    }
    edits.sort_by(|left, right| {
        (left.weight, left.key, left.value).cmp(&(right.weight, right.key, right.value))
    });
    edits
}

fn protected_name(name: &str) -> bool {
    looks_sensitive(name)
        || name
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|segment| {
                [
                    "AUTH",
                    "AUTHENTICATION",
                    "AUTHORIZATION",
                    "ACL",
                    "TLS",
                    "SSL",
                    "VERIFY",
                    "SECURITY",
                ]
                .iter()
                .any(|protected| protected.eq_ignore_ascii_case(segment))
            })
}

fn patch(edit: &Edit<'_>, new_line: &str, source: &str, path: &str) -> String {
    let line = edit.line;
    let eol = if source[edit.range.end..].starts_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let missing_newline = if edit.range.end == source.len() {
        "\\ No newline at end of file\n"
    } else {
        ""
    };
    format!(
        "--- a/{path}\n+++ b/{path}\n@@ -{line},1 +{line},1 @@\n-{}{eol}{missing_newline}+{new_line}{eol}{missing_newline}",
        edit.old_line
    )
}
