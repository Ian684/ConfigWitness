use configwitness_core::{
    DependencyEdge, DependencyGraph, DependencyKind, EvidenceKind, KeyId, LinkGuard, ScopeKind,
    SliceDirection, SourceSpan,
};

fn key(scope: ScopeKind, owner: &str, name: &str) -> KeyId {
    KeyId {
        scope,
        owner: owner.into(),
        name: name.into(),
    }
}

fn edge(from: &KeyId, to: &KeyId, guard: LinkGuard, evidence: EvidenceKind) -> DependencyEdge {
    DependencyEdge {
        from: from.clone(),
        to: to.clone(),
        kind: DependencyKind::FlowsTo,
        guard,
        evidence,
        source: SourceSpan::new("compose.yaml", 2, 12, 1, 3).unwrap(),
    }
}

#[test]
fn slices_upgrade_possible_paths_and_keep_evidence_without_joining_names() {
    let host = key(ScopeKind::HostInterpolation, "repo", "INPUT");
    let service = key(ScopeKind::Service, "api", "INPUT");
    let alternate = key(ScopeKind::Project, "repo", "NAMED");
    let app = key(ScopeKind::AppSettings, "api", "INPUT");
    let other = key(ScopeKind::AppSettings, "worker", "INPUT");
    let disabled = key(ScopeKind::AppSettings, "api", "DISABLED");
    let edges = [
        edge(&host, &service, LinkGuard::Unknown, EvidenceKind::Derived),
        edge(&host, &alternate, LinkGuard::Always, EvidenceKind::Observed),
        edge(
            &alternate,
            &service,
            LinkGuard::TrueInModel,
            EvidenceKind::Derived,
        ),
        edge(&service, &app, LinkGuard::Always, EvidenceKind::Derived),
        edge(
            &service,
            &disabled,
            LinkGuard::FalseInModel,
            EvidenceKind::Derived,
        ),
    ];
    let graph = DependencyGraph::new([other.clone(), disabled.clone()], edges, 32).unwrap();
    let forward = graph.slice(&host, SliceDirection::Forward).unwrap();
    assert!(forward.nodes.iter().all(|node| node.certain));
    let track = forward.path_to(&app).unwrap();
    assert_eq!(track.len(), 3);
    assert_eq!(track[0].to, alternate);
    assert_eq!(track[2].source.path.as_str(), "compose.yaml");
    assert!(forward.path_to(&other).is_none());
    assert!(forward.path_to(&disabled).is_none());
    let backward = graph.slice(&app, SliceDirection::Backward).unwrap();
    assert_eq!(backward.path_to(&host).unwrap().len(), 3);
}

#[test]
fn graph_reports_possible_cycles_without_promoting_them_to_certain_paths() {
    let a = key(ScopeKind::Service, "api", "A");
    let b = key(ScopeKind::Service, "api", "B");
    let c = key(ScopeKind::Service, "api", "C");
    let links = [
        edge(&a, &b, LinkGuard::Always, EvidenceKind::Heuristic),
        edge(&b, &a, LinkGuard::Unknown, EvidenceKind::Derived),
        edge(&b, &c, LinkGuard::Always, EvidenceKind::Observed),
        edge(&c, &c, LinkGuard::FalseInModel, EvidenceKind::Derived),
    ];
    let graph = DependencyGraph::new([], links, 10).unwrap();
    let slice = graph.slice(&a, SliceDirection::Forward).unwrap();
    assert_eq!(slice.nodes.len(), 2);
    assert!(slice.nodes.iter().all(|node| !node.certain));
    assert_eq!(graph.cycles(), vec![vec![a, b]]);
}
