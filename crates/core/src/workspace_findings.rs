use crate::{
    CandidateStatus, ConfigValue, DependencyEdge, DependencyGraph, DependencyKind,
    DiagnosticStatus, EvidenceKind, Finding, KeyId, LinkGuard, RuleCode, ScopeKind, Severity,
    WorkspaceError, WorkspaceIssueKind, WorkspaceScan,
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
    // CW009 says a host variable has no observed consumer. A Compose file
    // that could not be read or modelled may consume it, so the rule abstains.
    let compose_gap = scan.issues.iter().any(|issue| {
        matches!(
            issue.kind,
            WorkspaceIssueKind::Parse
                | WorkspaceIssueKind::UnsupportedSource
                | WorkspaceIssueKind::Read
                | WorkspaceIssueKind::Limit
        ) && issue
            .path
            .as_ref()
            .is_some_and(|path| looks_like_compose(path.as_str()))
    });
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
            && !compose_gap
            && !read_by_compose(&value.key.name)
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
                .filter(|edge| known_cycle_edge(edge))
                .cloned(),
            65536,
        )
        .map_err(|_| WorkspaceError::AnalysisLimit)?
        .cycles();
        let mut outgoing = BTreeMap::<_, Vec<_>>::new();
        for (position, edge) in scan.dependencies.iter().enumerate() {
            if edge.guard != LinkGuard::FalseInModel {
                outgoing
                    .entry(&edge.from)
                    .or_default()
                    .push((position, edge));
            }
        }
        let possible = cycles
            .into_iter()
            .filter(|cycle| certain.binary_search(cycle).is_err())
            .map(|cycle| (cycle, false))
            .collect::<Vec<_>>();
        for (cycle, known) in certain
            .into_iter()
            .map(|cycle| (cycle, true))
            .chain(possible)
        {
            let mut edges = cycle
                .iter()
                .filter_map(|key| outgoing.get(key))
                .flatten()
                .filter(|(_, edge)| {
                    (!known || known_cycle_edge(edge)) && cycle.binary_search(&edge.to).is_ok()
                })
                .collect::<Vec<_>>();
            edges.sort_unstable_by_key(|(position, _)| *position);
            let sources = edges
                .into_iter()
                .take(32)
                .map(|(_, edge)| edge.source.clone())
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

fn known_cycle_edge(edge: &DependencyEdge) -> bool {
    matches!(edge.guard, LinkGuard::Always | LinkGuard::TrueInModel)
        && matches!(
            edge.evidence,
            EvidenceKind::Observed | EvidenceKind::Derived
        )
}

/// A Compose file by name: `compose.yaml`, `docker-compose.override.yml`,
/// `docker-compose.caddy.yml`, ...
fn looks_like_compose(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.contains("compose") && (name.ends_with(".yml") || name.ends_with(".yaml"))
}

/// Variables that Docker Compose itself reads from the project `.env`
/// (Compose 2.40 environment variables), so they have a consumer even when no
/// file references them.
fn read_by_compose(name: &str) -> bool {
    name.starts_with("COMPOSE_")
        || matches!(
            name,
            "DOCKER_HOST"
                | "DOCKER_CONTEXT"
                | "DOCKER_CERT_PATH"
                | "DOCKER_TLS_VERIFY"
                | "DOCKER_DEFAULT_PLATFORM"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SourceSpan;

    #[test]
    fn an_uncertain_extension_preserves_the_proven_dependency_cycle() {
        let key = |name: &str| KeyId {
            scope: ScopeKind::Project,
            owner: "test".to_owned(),
            name: name.to_owned(),
        };
        let edge = |from, to, guard, path| DependencyEdge {
            from: key(from),
            to: key(to),
            kind: DependencyKind::DependsOn,
            guard,
            evidence: EvidenceKind::Derived,
            source: SourceSpan::new(path, 0, 1, 1, 1).unwrap(),
        };
        let scan = WorkspaceScan {
            schema_version: "confsequence-scan/1",
            scenario_id: "test".to_owned(),
            analysis_id: String::new(),
            files: Vec::new(),
            values: Vec::new(),
            dependencies: vec![
                edge("A", "B", LinkGuard::Always, "a.json"),
                edge("B", "A", LinkGuard::TrueInModel, "b.json"),
                edge("A", "B", LinkGuard::Unknown, "possible.json"),
                edge("B", "C", LinkGuard::Unknown, "c.json"),
                edge("C", "B", LinkGuard::Always, "d.json"),
                edge("D", "D", LinkGuard::FalseInModel, "inactive.json"),
            ],
            findings: Vec::new(),
            issues: Vec::new(),
            example_environment: None,
            checked_rules: Vec::new(),
        };
        let result = findings(&scan).unwrap();
        let proven = result
            .iter()
            .find(|finding| finding.status == DiagnosticStatus::ProvenInModel)
            .expect("the certain A/B subset must be reported");
        assert_eq!(proven.keys, [key("A"), key("B")]);
        assert_eq!(
            proven
                .sources
                .iter()
                .map(|source| source.path.as_str())
                .collect::<Vec<_>>(),
            ["a.json", "b.json"]
        );
        let possible = result
            .iter()
            .find(|finding| finding.status == DiagnosticStatus::Inconclusive)
            .unwrap();
        assert_eq!(possible.keys, [key("A"), key("B"), key("C")]);
        assert_eq!(result.len(), 2);
    }
}
