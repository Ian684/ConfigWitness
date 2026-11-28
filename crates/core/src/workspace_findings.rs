use crate::{
    CandidateStatus, ConfigValue, DependencyGraph, DependencyKind, DiagnosticStatus, EvidenceKind,
    Finding, KeyId, LinkGuard, RuleCode, ScopeKind, Severity, WorkspaceError, WorkspaceScan,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn findings(scan: &WorkspaceScan) -> Result<Vec<Finding>, WorkspaceError> {
    let mut findings = Vec::new();
    let used = scan
        .dependencies
        .iter()
        .filter(|edge| edge.guard != LinkGuard::FalseInModel)
        .map(|edge| &edge.from)
        .collect::<BTreeSet<_>>();
    let values: BTreeMap<&KeyId, &ConfigValue> = scan
        .values
        .iter()
        .map(|value| (&value.key, &value.value))
        .collect();
    for value in &scan.values {
        let overridden = value
            .candidates
            .iter()
            .filter(|candidate| candidate.status == CandidateStatus::Overridden)
            .map(|candidate| candidate.definition.source.clone())
            .collect::<Vec<_>>();
        if !overridden.is_empty() {
            findings.push(Finding::new(
                RuleCode::CW003,
                "comparable-precedence",
                DiagnosticStatus::Candidate,
                Severity::Note,
                vec![value.key.clone()],
                overridden,
            ));
        }
        let sample = value.candidates.iter().find(|candidate| {
            candidate
                .definition
                .precedence_rule
                .starts_with("example-dotenv/")
        });
        if value.key.scope == ScopeKind::HostInterpolation
            && !used.contains(&value.key)
            && let Some(candidate) = sample
        {
            findings.push(Finding::new(
                RuleCode::CW009,
                "no-observed-consumer",
                DiagnosticStatus::Candidate,
                Severity::Note,
                vec![value.key.clone()],
                vec![candidate.definition.source.clone()],
            ));
        }
    }
    for edge in &scan.dependencies {
        if edge.kind != DependencyKind::References {
            continue;
        }
        let (status, severity) = match values.get(&edge.from) {
            Some(ConfigValue::Missing {})
                if matches!(edge.guard, LinkGuard::Always | LinkGuard::TrueInModel) =>
            {
                (DiagnosticStatus::ProvenInModel, Severity::Warning)
            }
            None
            | Some(
                ConfigValue::Missing {}
                | ConfigValue::Unknown { .. }
                | ConfigValue::Conflict { .. },
            ) if edge.guard != LinkGuard::FalseInModel => {
                (DiagnosticStatus::Inconclusive, Severity::Note)
            }
            _ => continue,
        };
        findings.push(Finding::new(
            RuleCode::CW004,
            "source-availability",
            status,
            severity,
            vec![edge.from.clone(), edge.to.clone()],
            vec![edge.source.clone()],
        ));
    }
    let graph = scan
        .dependency_graph()
        .map_err(|_| WorkspaceError::AnalysisLimit)?;
    let cycles = graph.cycles();
    if !cycles.is_empty() {
        let certain = DependencyGraph::new(
            scan.values.iter().map(|value| value.key.clone()),
            scan.dependencies
                .iter()
                .filter(|edge| {
                    matches!(edge.guard, LinkGuard::Always | LinkGuard::TrueInModel)
                        && matches!(
                            edge.evidence,
                            EvidenceKind::Observed | EvidenceKind::Derived
                        )
                })
                .cloned(),
            65536,
        )
        .map_err(|_| WorkspaceError::AnalysisLimit)?
        .cycles();
        for cycle in cycles {
            let known = certain.iter().any(|component| component == &cycle);
            let members = cycle.iter().collect::<BTreeSet<_>>();
            let sources = scan
                .dependencies
                .iter()
                .filter(|edge| {
                    edge.guard != LinkGuard::FalseInModel
                        && members.contains(&edge.from)
                        && members.contains(&edge.to)
                })
                .take(32)
                .map(|edge| edge.source.clone())
                .collect();
            findings.push(Finding::new(
                RuleCode::CW004,
                "dependency-cycle",
                if known {
                    DiagnosticStatus::ProvenInModel
                } else {
                    DiagnosticStatus::Inconclusive
                },
                Severity::Warning,
                cycle,
                sources,
            ));
        }
    }
    if findings.len() > 32768 {
        return Err(WorkspaceError::AnalysisLimit);
    }
    Ok(findings)
}
