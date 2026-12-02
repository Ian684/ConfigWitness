use confsequence_core::{
    ConfigValue, DiagnosticStatus, RelativePath, RuleCode, Scalar, Scenario, ScopeKind,
    scan_workspace, scan_workspace_until,
};
use std::{cell::Cell, path::Path};

#[test]
fn workspace_cancellation_takes_priority_over_opening_the_root() {
    let result = scan_workspace_until(
        Path::new("no-such-workspace"),
        &Scenario::working_tree(),
        &|| true,
    );
    assert!(matches!(
        result,
        Err(confsequence_core::WorkspaceError::Cancelled)
    ));
}

#[test]
fn workspace_scan_unwinds_after_a_cancellation_checkpoint() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let calls = Cell::new(0);
    let result = scan_workspace_until(&root, &Scenario::working_tree(), &|| {
        calls.set(calls.get() + 1);
        calls.get() >= 4
    });
    assert!(matches!(
        result,
        Err(confsequence_core::WorkspaceError::Cancelled)
    ));
    assert_eq!(calls.get(), 4);
}

#[test]
fn explicit_environment_and_image_metadata_resolve_scoped_sources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let mut scenario = Scenario::working_tree();
    scenario.id = "testing".to_owned();
    scenario.compose_files = vec![RelativePath::new("with-declared-env.yaml").unwrap()];
    scenario.env_files = vec![RelativePath::new("declared.env").unwrap()];
    scenario.environment_ref = Some(RelativePath::new("scenario-environment.json").unwrap());
    scenario.image_metadata_ref = Some(RelativePath::new("scenario-image.json").unwrap());
    let report = scan_workspace(&root, &scenario).unwrap();
    assert!(report.example_environment.is_none());
    let value = |scope, name| {
        report
            .values
            .iter()
            .find(|value| value.key.scope == scope && value.key.name == name)
            .unwrap()
    };
    let known = |text: &str| ConfigValue::Known {
        value: Scalar::String(text.to_owned()),
    };
    assert_eq!(value(ScopeKind::Service, "PORT").value, known("9090"));
    assert_eq!(value(ScopeKind::Process, "PORT").value, known("9090"));
    assert_eq!(value(ScopeKind::AppSettings, "PORT").value, known("9090"));
    assert!(
        report
            .dependencies
            .iter()
            .any(|edge| edge.from.scope == ScopeKind::ContainerRuntime
                && edge.to.scope == ScopeKind::Process
                && edge.source.path.as_str() == "scenario-environment.json")
    );
    let port = value(ScopeKind::ContainerRuntime, "PORT");
    assert_eq!(port.value, known("9090"));
    assert!(
        port.candidates
            .iter()
            .any(|candidate| candidate.definition.source.path.as_str() == "scenario-image.json")
    );
    assert_eq!(
        value(ScopeKind::ContainerRuntime, "IMAGE_DEFAULT").value,
        known("on")
    );
    assert_eq!(
        value(ScopeKind::ContainerRuntime, "OPTIONAL_DIAGNOSTIC").value,
        known("trace")
    );
    assert_eq!(
        value(ScopeKind::ContainerRuntime, "EXTERNAL").value,
        ConfigValue::Redacted {}
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == RuleCode::CW001 && f.status == DiagnosticStatus::ProvenInModel)
    );
    let json = serde_json::to_string(&report).unwrap();
    for canary in [
        "workspace-env-metadata-canary",
        "workspace-example-canary",
        "unselected-workspace-canary",
    ] {
        assert!(!json.contains(canary));
    }
}

#[test]
fn unavailable_environment_and_unknown_adapter_never_claim_example_values() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let mut scenario = Scenario::working_tree();
    scenario.environment_ref = Some(RelativePath::new("not-provided.json").unwrap());
    let report = scan_workspace(&root, &scenario).unwrap();
    assert!(report.example_environment.is_none());
    assert!(report.issues.iter().any(|issue| {
        issue
            .path
            .as_ref()
            .is_some_and(|path| path.as_str() == "not-provided.json")
    }));
    assert!(
        !report
            .values
            .iter()
            .any(|value| value.key.scope == ScopeKind::Service)
    );
    scenario.environment_ref = None;
    scenario
        .versions
        .insert("compose".to_owned(), "99.0.0".to_owned());
    let report = scan_workspace(&root, &scenario).unwrap();
    assert!(report.example_environment.is_none());
    assert!(
        !report
            .values
            .iter()
            .any(|value| value.key.scope == ScopeKind::Service)
    );
    assert!(!report.issues.is_empty());
}

fn cw009_names(files: &[(&str, &str)], tag: &str) -> Vec<String> {
    let root =
        std::env::temp_dir().join(format!("confsequence-cw009-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (name, text) in files {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), text).unwrap();
    }
    let report = scan_workspace(&root, &Scenario::working_tree()).unwrap();
    let mut names: Vec<String> = report
        .findings
        .iter()
        .filter(|finding| finding.rule == RuleCode::CW009)
        .flat_map(|finding| finding.keys.iter().map(|key| key.name.clone()))
        .collect();
    names.sort();
    let _ = std::fs::remove_dir_all(&root);
    names
}

// Found on real projects (2026-11-30): langgenius/dify sets COMPOSE_PROFILES
// in .env.example, which Compose itself reads; supabase/supabase had 72
// candidates because the Compose file that uses them could not be modelled.
#[test]
fn cw009_skips_compose_variables_and_abstains_when_a_compose_file_is_not_modelled() {
    let example = (
        ".env.example",
        "UNUSED_SETTING=1\nCOMPOSE_PROFILES=web\nUSED=1\n",
    );
    let modelled = (
        "compose.yaml",
        "services:\n  api:\n    image: x\n    environment:\n      A: ${USED}\n",
    );
    assert_eq!(
        cw009_names(&[example, modelled], "modelled"),
        vec!["UNUSED_SETTING".to_owned()]
    );

    let not_modelled = (
        "compose.yaml",
        "include:\n  - other.yaml\nservices:\n  api:\n    image: x\n",
    );
    assert!(cw009_names(&[example, not_modelled], "gap").is_empty());
}
