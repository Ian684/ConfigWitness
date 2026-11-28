use crate::git_snapshot::{Git, check_git_cancel};
use crate::workspace_scan::{scan_inventory_until, validate_scenario};
use crate::{
    ConfigValue, DependencyEdge, Finding, GitDiffError, ImpactSlice, KeyId, RelativePath,
    Resolution, ResolutionCandidate, Rule, RuleCode, Scenario, SliceDirection, SourceSpan,
    SyntaxChange, WorkspaceError, WorkspaceIssue, WorkspaceScan,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const MAX_IMPACT_SLICES: usize = 128;
const MAX_IMPACT_NODES: usize = 8192;

#[derive(Debug, Serialize)]
pub struct SemanticDiff {
    pub schema_version: &'static str,
    pub scenario_id: String,
    pub base_revision: String,
    pub head_revision: String,
    pub syntax: Vec<SyntaxChange>,
    pub unsupported_syntax_paths: usize,
    pub keys: Vec<KeyChange>,
    pub links_added: Vec<DependencyEdge>,
    pub links_removed: Vec<DependencyEdge>,
    pub findings: Vec<FindingChange>,
    pub constraints: Vec<ConstraintChange>,
    pub base_issues: Vec<WorkspaceIssue>,
    pub head_issues: Vec<WorkspaceIssue>,
    pub impact_truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct KeyChange {
    pub key: KeyId,
    pub effective: EffectiveChange,
    pub definitions_changed: bool,
    pub provenance_changed: bool,
    pub links_changed: bool,
    pub base_value: Option<ConfigValue>,
    pub head_value: Option<ConfigValue>,
    pub base_definitions: Vec<ResolutionCandidate>,
    pub head_definitions: Vec<ResolutionCandidate>,
    pub head_impact: Option<ImpactSlice>,
    pub base_impact: Option<ImpactSlice>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveChange {
    Unchanged,
    Changed,
    Inconclusive,
}

#[derive(Debug, Serialize)]
pub struct FindingChange {
    pub transition: FindingTransition,
    pub base: Option<Finding>,
    pub head: Option<Finding>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingTransition {
    New,
    Fixed,
    Persistent,
    CoverageInconclusive,
}

#[derive(Debug, Serialize)]
pub struct ConstraintChange {
    pub code: RuleCode,
    pub rule_id: String,
    pub keys: Vec<KeyId>,
    pub base_sources: Vec<SourceSpan>,
    pub head_sources: Vec<SourceSpan>,
}

/// Compare committed snapshots without a checkout or workspace writes.
pub fn diff_git(
    path: &Path,
    base: &str,
    head: &str,
    scenario: &Scenario,
) -> Result<SemanticDiff, GitDiffError> {
    diff_git_with_rules(path, base, head, scenario, &[])
}

pub fn diff_git_with_rules(
    path: &Path,
    base: &str,
    head: &str,
    scenario: &Scenario,
    rules: &[Rule],
) -> Result<SemanticDiff, GitDiffError> {
    diff_git_with_rules_until(path, base, head, scenario, rules, &|| false)
}

/// Compare committed snapshots with cancellation checkpoints between Git reads and analysis.
pub fn diff_git_with_rules_until(
    path: &Path,
    base: &str,
    head: &str,
    scenario: &Scenario,
    rules: &[Rule],
    stop: &dyn Fn() -> bool,
) -> Result<SemanticDiff, GitDiffError> {
    check_git_cancel(stop)?;
    validate_scenario(scenario).map_err(|_| GitDiffError::Scenario)?;
    if scenario.revision.is_some() {
        return Err(GitDiffError::Scenario);
    }
    let git = Git::open(path)?;
    check_git_cancel(stop)?;
    let base_revision = git.revision(base)?;
    check_git_cancel(stop)?;
    let head_revision = git.revision(head)?;
    check_git_cancel(stop)?;
    let (syntax, unsupported_syntax_paths) = git.syntax(&base_revision, &head_revision)?;
    let mut selected = scenario.clone();
    selected.revision = Some(base_revision.clone());
    let mut base = scan_inventory_until(
        git.inventory(&base_revision, &selected, stop)?,
        &selected,
        stop,
    )
    .map_err(analysis_error)?;
    selected.revision = Some(head_revision.clone());
    let mut head = scan_inventory_until(
        git.inventory(&head_revision, &selected, stop)?,
        &selected,
        stop,
    )
    .map_err(analysis_error)?;
    if !rules.is_empty() {
        base.add_rules(rules).map_err(|_| GitDiffError::Analysis)?;
        head.add_rules(rules).map_err(|_| GitDiffError::Analysis)?;
    }
    check_git_cancel(stop)?;
    let changes = semantic_changes(&base, &head, scenario, &syntax)?;
    check_git_cancel(stop)?;
    let findings = finding_changes(&base, &head);
    let constraints = constraint_changes(&base.checked_rules, &head.checked_rules)?;
    Ok(SemanticDiff {
        schema_version: "configwitness-diff/1",
        scenario_id: selected.id,
        base_revision,
        head_revision,
        syntax,
        unsupported_syntax_paths,
        keys: changes.keys,
        links_added: changes.added,
        links_removed: changes.removed,
        findings,
        constraints,
        base_issues: base.issues,
        head_issues: head.issues,
        impact_truncated: changes.impact_truncated,
    })
}

fn analysis_error(error: WorkspaceError) -> GitDiffError {
    match error {
        WorkspaceError::Cancelled => GitDiffError::Cancelled,
        _ => GitDiffError::Analysis,
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct ConstraintId<'a> {
    code: RuleCode,
    id: &'a str,
    keys: Vec<&'a KeyId>,
    path: Option<&'a RelativePath>,
}

fn index_constraints(rules: &[Rule]) -> BTreeMap<ConstraintId<'_>, Vec<&Rule>> {
    let mut index = BTreeMap::<_, Vec<_>>::new();
    for rule in rules {
        index
            .entry(ConstraintId {
                code: rule.code,
                id: &rule.id,
                keys: rule.keys().into_iter().collect(),
                path: rule.source.as_ref().map(|source| &source.path),
            })
            .or_default()
            .push(rule);
    }
    index
}

fn constraint_changes(base: &[Rule], head: &[Rule]) -> Result<Vec<ConstraintChange>, GitDiffError> {
    let before = index_constraints(base);
    let after = index_constraints(head);
    let all = before.keys().chain(after.keys()).collect::<BTreeSet<_>>();
    let mut changes = Vec::new();
    let normalized = |rules: &[&Rule]| -> Result<Vec<Vec<u8>>, GitDiffError> {
        let mut signatures = rules
            .iter()
            .map(|rule| signature(&(&rule.when, &rule.requires, rule.severity)))
            .collect::<Result<Vec<_>, _>>()?;
        signatures.sort_unstable();
        Ok(signatures)
    };
    let sources = |rules: &[&Rule]| {
        rules
            .iter()
            .filter_map(|rule| rule.source.clone())
            .collect()
    };
    for id in all {
        let baseline = before.get(id).map_or(&[][..], Vec::as_slice);
        let current = after.get(id).map_or(&[][..], Vec::as_slice);
        if normalized(baseline)? != normalized(current)? {
            changes.push(ConstraintChange {
                code: id.code,
                rule_id: id.id.to_owned(),
                keys: id.keys.iter().map(|key| (*key).clone()).collect(),
                base_sources: sources(baseline),
                head_sources: sources(current),
            });
        }
    }
    Ok(changes)
}

fn finding_changes(base: &WorkspaceScan, head: &WorkspaceScan) -> Vec<FindingChange> {
    let index = |findings: &[Finding]| {
        findings
            .iter()
            .map(|finding| (finding.fingerprint.clone(), finding.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let mut before = index(&base.findings);
    let mut result = Vec::new();
    for after in &head.findings {
        let base = before.remove(&after.fingerprint);
        let transition = if base.is_some() {
            FindingTransition::Persistent
        } else {
            FindingTransition::New
        };
        result.push(FindingChange {
            transition,
            base,
            head: Some(after.clone()),
        });
    }
    for base in before.into_values() {
        let missing_coverage = head.issues.iter().any(|issue| {
            issue.path.as_ref().is_none_or(|path| {
                base.sources.is_empty() || base.sources.iter().any(|source| source.path == *path)
            })
        });
        result.push(FindingChange {
            transition: if missing_coverage {
                FindingTransition::CoverageInconclusive
            } else {
                FindingTransition::Fixed
            },
            base: Some(base),
            head: None,
        });
    }
    result
}

struct SemanticChanges {
    keys: Vec<KeyChange>,
    removed: Vec<DependencyEdge>,
    added: Vec<DependencyEdge>,
    impact_truncated: bool,
}

fn semantic_changes(
    base: &WorkspaceScan,
    head: &WorkspaceScan,
    scenario: &Scenario,
    syntax: &[SyntaxChange],
) -> Result<SemanticChanges, GitDiffError> {
    let base_graph = base
        .dependency_graph()
        .map_err(|_| GitDiffError::Analysis)?;
    let head_graph = head
        .dependency_graph()
        .map_err(|_| GitDiffError::Analysis)?;
    let touched_paths = syntax
        .iter()
        .flat_map(|change| std::iter::once(&change.path).chain(change.previous_path.as_ref()))
        .filter_map(|path| {
            if let Some(root) = &scenario.root {
                path.as_str().strip_prefix(root.as_str())?.strip_prefix('/')
            } else {
                Some(path.as_str())
            }
        })
        .collect::<BTreeSet<_>>();
    let base_values = base
        .values
        .iter()
        .map(|value| (&value.key, value))
        .collect::<BTreeMap<_, _>>();
    let head_values = head
        .values
        .iter()
        .map(|value| (&value.key, value))
        .collect::<BTreeMap<_, _>>();
    let before_links = links(&base.dependencies)?;
    let after_links = links(&head.dependencies)?;
    let removed = before_links
        .iter()
        .filter_map(|(signature, edge)| {
            (!after_links.contains_key(signature)).then_some((*edge).clone())
        })
        .collect::<Vec<_>>();
    let added = after_links
        .iter()
        .filter_map(|(signature, edge)| {
            (!before_links.contains_key(signature)).then_some((*edge).clone())
        })
        .collect::<Vec<_>>();
    let affected = added
        .iter()
        .chain(&removed)
        .flat_map(|edge| [&edge.from, &edge.to])
        .collect::<BTreeSet<_>>();
    let keys = base_values
        .keys()
        .chain(head_values.keys())
        .copied()
        .chain(affected.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut changes = Vec::new();
    let mut impact_truncated = false;
    let mut slices_left = MAX_IMPACT_SLICES;
    let mut nodes_left = MAX_IMPACT_NODES;
    for key in keys {
        let before = base_values.get(key).copied();
        let after = head_values.get(key).copied();
        let bv = before.map(|value| &value.value);
        let hv = after.map(|value| &value.value);
        let secret = [bv, hv]
            .into_iter()
            .flatten()
            .any(|value| matches!(value, ConfigValue::Redacted {}));
        let definitions_changed =
            definitions(before, secret, false)? != definitions(after, secret, false)?;
        let provenance_changed =
            definitions(before, true, true)? != definitions(after, true, true)?;
        let links_changed = affected.contains(key);
        let source_changed = [before, after].into_iter().flatten().any(|value| {
            value
                .candidates
                .iter()
                .any(|candidate| touched_paths.contains(candidate.definition.source.path.as_str()))
        });
        let effective = match (bv, hv) {
            (Some(left), Some(right)) if uncertain(left) || uncertain(right) => {
                if !same_state(left, right)
                    || source_changed
                    || definitions_changed
                    || links_changed
                {
                    EffectiveChange::Inconclusive
                } else {
                    EffectiveChange::Unchanged
                }
            }
            (Some(value), None) | (None, Some(value)) if uncertain(value) => {
                EffectiveChange::Inconclusive
            }
            _ if bv == hv => EffectiveChange::Unchanged,
            _ => EffectiveChange::Changed,
        };
        if effective == EffectiveChange::Unchanged
            && !definitions_changed
            && !provenance_changed
            && !links_changed
        {
            continue;
        }
        let mut impacts = if effective != EffectiveChange::Unchanged || links_changed {
            [&base_graph, &head_graph].map(|graph| {
                if slices_left == 0 || nodes_left == 0 {
                    impact_truncated = true;
                    return None;
                }
                let slice = graph.slice(key, SliceDirection::Forward).ok()?;
                slices_left -= 1;
                if slice.nodes.len() > nodes_left {
                    impact_truncated = true;
                    return None;
                }
                nodes_left -= slice.nodes.len();
                Some(slice)
            })
        } else {
            [None, None]
        };
        let public_value = |value: Option<&ConfigValue>| {
            value.map(|value| {
                if secret {
                    ConfigValue::Redacted {}
                } else {
                    value.clone()
                }
            })
        };
        let public_definitions = |resolution: Option<&Resolution>| {
            resolution
                .iter()
                .flat_map(|resolution| resolution.candidates.iter().cloned())
                .map(|mut candidate| {
                    if secret {
                        candidate.definition.value = ConfigValue::Redacted {};
                    }
                    candidate
                })
                .collect()
        };
        changes.push(KeyChange {
            key: key.clone(),
            effective,
            definitions_changed,
            provenance_changed,
            links_changed,
            base_value: public_value(bv),
            head_value: public_value(hv),
            base_definitions: public_definitions(before),
            head_definitions: public_definitions(after),
            base_impact: impacts[0].take(),
            head_impact: impacts[1].take(),
        });
    }
    Ok(SemanticChanges {
        keys: changes,
        added,
        removed,
        impact_truncated,
    })
}

fn uncertain(value: &ConfigValue) -> bool {
    matches!(
        value,
        ConfigValue::Conflict { .. } | ConfigValue::Unknown { .. } | ConfigValue::Redacted {}
    )
}

fn same_state(left: &ConfigValue, right: &ConfigValue) -> bool {
    left == right
        || matches!(
            (left, right),
            (ConfigValue::Conflict { .. }, ConfigValue::Conflict { .. })
        )
}

fn definitions(
    value: Option<&Resolution>,
    secret: bool,
    provenance: bool,
) -> Result<Vec<Vec<u8>>, GitDiffError> {
    let mut signatures = Vec::new();
    for candidate in value.into_iter().flat_map(|value| &value.candidates) {
        let definition = &candidate.definition;
        let comparable = (!secret && !provenance).then_some(&definition.value);
        let comparable = comparable.map(|value| match value {
            ConfigValue::Conflict { .. } => ConfigValue::Conflict {
                definitions: Vec::new(),
            },
            value => value.clone(),
        });
        let path: Option<&RelativePath> = provenance.then_some(&definition.source.path);
        let status = provenance.then_some(candidate.status);
        let rule = if definition.precedence_rule.starts_with("example-dotenv/") {
            "example-dotenv"
        } else {
            &definition.precedence_rule
        };
        signatures.push(signature(&(
            rule,
            &definition.adapter_version,
            &definition.evidence,
            path,
            status,
            comparable,
        ))?);
    }
    signatures.sort_unstable();
    Ok(signatures)
}

fn links(edges: &[DependencyEdge]) -> Result<BTreeMap<Vec<u8>, &DependencyEdge>, GitDiffError> {
    let mut links = BTreeMap::new();
    for edge in edges {
        links.insert(
            signature(&(
                &edge.from,
                &edge.to,
                edge.kind,
                edge.guard,
                &edge.evidence,
                &edge.source.path,
            ))?,
            edge,
        );
    }
    Ok(links)
}

fn signature(record: &impl Serialize) -> Result<Vec<u8>, GitDiffError> {
    serde_json::to_vec(record).map_err(|_| GitDiffError::Analysis)
}
