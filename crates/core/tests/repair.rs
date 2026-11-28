use configwitness_core::{
    DomainBook, RelativePath, RepairError, RepairRequest, RepairStatus, RuleBook, Scenario,
    apply_repair, preview_repair, preview_repair_until,
};
use std::path::Path;

const RULES: &str = r#"{"schema_version":"configwitness-rules/1","rules":[
  {"id":"published-port","code":"CW005","severity":"warning","requires":{
    "op":"compare","operation":"equal",
    "left":{"kind":"key","key":{"scope":"service","owner":"api","name":"PORT"}},
    "right":{"kind":"literal","value":{"type":"string","value":"9080"}}
  }},
  {"id":"protect-auth","code":"CW006","severity":"error","requires":{
    "op":"compare","operation":"equal",
    "left":{"kind":"key","key":{"scope":"service","owner":"worker","name":"PORT"}},
    "right":{"kind":"literal","value":{"type":"string","value":"7777"}}
  }}
]}"#;

const DOMAIN: &str = r#"{"schema_version":"configwitness-domain/1","variables":[
  {"key":{"scope":"host_interpolation","owner":"workspace","name":"HOST_PORT"},
   "weight":2,"values":[{"state":"known","value":{"type":"string","value":"9080"}}]}
]}"#;

#[test]
fn preview_reparses_the_downstream_service_and_keeps_the_workspace_intact() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let path = RelativePath::new(".env.example").unwrap();
    let before = std::fs::read(fixture.join(path.as_str())).unwrap();
    let workbook = RuleBook::parse_json(RULES.as_bytes()).unwrap();
    let domain = DomainBook::parse_json(DOMAIN.as_bytes()).unwrap();
    let scenario = Scenario::working_tree();
    let request = || RepairRequest {
        rules: &workbook.rules,
        rule_id: "published-port",
        domain: &domain,
        allowed: std::slice::from_ref(&path),
        max_candidates: 3,
    };
    let checkpoints = std::cell::Cell::new(0);
    let cancelled = preview_repair_until(&fixture, &scenario, request(), &|| {
        checkpoints.set(checkpoints.get() + 1);
        checkpoints.get() >= 4
    });
    assert!(matches!(cancelled, Err(RepairError::Cancelled)));
    assert_eq!(std::fs::read(fixture.join(path.as_str())).unwrap(), before);
    let report = preview_repair(&fixture, &scenario, request()).unwrap();
    assert_eq!(report.status, RepairStatus::Verified);
    let plan = &report.candidates[0];
    assert!(plan.patch.contains("-HOST_PORT=8080"));
    assert!(plan.patch.contains("+HOST_PORT=9080"));
    assert!(!plan.patch.contains("workspace-example-canary"));
    assert_eq!(plan.cost.weight, 2);
    assert_eq!(plan.impact.nodes[0].key.name, "PORT");
    assert_eq!(std::fs::read(fixture.join(path.as_str())).unwrap(), before);
}

#[test]
fn preview_refuses_a_candidate_that_breaks_a_protected_threshold() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let workbook = RuleBook::parse_json(RULES.as_bytes()).unwrap();
    let mut rules = workbook.rules;
    let mut guard = rules[0].clone();
    guard.id = "keep-port".into();
    guard.requires = configwitness_core::RuleExpr::Not {
        term: Box::new(guard.requires),
    };
    rules.push(guard);
    let domain = DomainBook::parse_json(DOMAIN.as_bytes()).unwrap();
    let path = RelativePath::new(".env.example").unwrap();
    let report = preview_repair(
        &fixture,
        &Scenario::working_tree(),
        RepairRequest {
            rules: &rules,
            rule_id: "published-port",
            domain: &domain,
            allowed: &[path],
            max_candidates: 3,
        },
    )
    .unwrap();
    assert_eq!(report.status, RepairStatus::NoSafeCandidate);
    assert_eq!(report.rejected_protected, 1);
    assert!(report.candidates.is_empty());
}

#[test]
fn apply_rejects_a_stale_preview_and_preserves_a_backup_of_the_selected_bytes() {
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = Scratch(
        std::env::temp_dir().join(format!("configwitness-repair-test-{}", std::process::id())),
    );
    std::fs::create_dir(&root.0).unwrap();
    let path = RelativePath::new(".env.example").unwrap();
    let file = root.0.join(path.as_str());
    std::fs::write(root.0.join("compose.yaml"),
        "services:\n  api:\n    environment:\n      PORT: '${HOST_PORT}'\n  worker:\n    environment:\n      PORT: '7777'\n").unwrap();
    let before = b"HOST_PORT=8080\r\nOTHER=1\r\n";
    std::fs::write(&file, before).unwrap();
    let workbook = RuleBook::parse_json(RULES.as_bytes()).unwrap();
    let domain = DomainBook::parse_json(DOMAIN.as_bytes()).unwrap();
    let request = || RepairRequest {
        rules: &workbook.rules,
        rule_id: "published-port",
        domain: &domain,
        allowed: std::slice::from_ref(&path),
        max_candidates: 1,
    };
    let scenario = Scenario::working_tree();
    let report = preview_repair(&root.0, &scenario, request()).unwrap();
    let candidate = &report.candidates[0];
    std::fs::write(&file, b"HOST_PORT=8081\r\nOTHER=1\r\n").unwrap();
    assert_eq!(
        apply_repair(&root.0, &scenario, request(), &candidate.id).unwrap_err(),
        RepairError::Stale
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        b"HOST_PORT=8081\r\nOTHER=1\r\n"
    );
    std::fs::write(&file, before).unwrap();
    let result = apply_repair(&root.0, &scenario, request(), &candidate.id).unwrap();
    assert_eq!(
        std::fs::read(&file).unwrap(),
        b"HOST_PORT=9080\r\nOTHER=1\r\n"
    );
    assert_eq!(
        std::fs::read(root.0.join(result.backup.as_str())).unwrap(),
        before
    );
    assert_eq!(result.after_analysis_id, candidate.after_analysis_id);
    assert!(!root.0.join(".configwitness-repair.lock").exists());
}
