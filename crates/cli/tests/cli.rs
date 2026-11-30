use std::process::Command;

#[test]
fn scan_and_explain_use_only_selected_workspace_sources() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let scan = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .args(["scan", fixture.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert!(
        scan.status.success(),
        "{}",
        String::from_utf8_lossy(&scan.stderr)
    );
    let text = String::from_utf8(scan.stdout).unwrap();
    for hidden in [
        "workspace-example-canary",
        "unselected-workspace-canary",
        "blocked.py",
        "ignored/no.py",
        "nested/omit.toml",
        "IGNORED_FIXTURE",
    ] {
        assert!(!text.contains(hidden), "{hidden}");
    }
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["schema_version"], "configwitness-scan/1");
    assert!(
        parsed["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file["path"] == "nested/keep.toml")
    );
    let explain = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .args([
            "explain",
            "PORT",
            "--root",
            fixture.to_str().unwrap(),
            "--scope",
            "service:api",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert!(
        explain.status.success(),
        "{}",
        String::from_utf8_lossy(&explain.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&explain.stdout).unwrap();
    assert_eq!(parsed["matches"][0]["value"]["value"]["value"], "8080");
    assert!(
        parsed["matches"][0]["upstream"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["from"]["name"] == "HOST_PORT"
                && link["source"]["path"] == "compose.yaml")
    );
}

#[test]
fn graph_exports_focused_dot() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let graph = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .args([
            "graph",
            "--workspace",
            fixture.to_str().unwrap(),
            "--root",
            "HOST_PORT",
            "--format",
            "dot",
        ])
        .output()
        .unwrap();
    assert!(
        graph.status.success(),
        "{}",
        String::from_utf8_lossy(&graph.stderr)
    );
    let dot = String::from_utf8(graph.stdout).unwrap();
    assert!(dot.starts_with("digraph configuration {"));
    assert!(dot.contains("service:api PORT"));
    assert!(!dot.contains("worker"));
}

#[test]
fn scan_exports_typed_findings_and_redacted_sarif() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let rules = fixture.join("configwitness.rules.json");
    let scan = |format| {
        let output = Command::new(env!("CARGO_BIN_EXE_configwitness"))
            .args([
                "scan",
                fixture.to_str().unwrap(),
                "--rules",
                rules.to_str().unwrap(),
                "--format",
                format,
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let json = String::from_utf8(output.stdout).unwrap();
        assert!(!json.contains("workspace-example-canary"));
        assert!(!json.contains("private-literal-canary"));
        serde_json::from_str::<serde_json::Value>(&json).unwrap()
    };
    let report = scan("json");
    let findings = report["findings"].as_array().unwrap();
    for (code, status) in [
        ("CW001", "inconclusive"),
        ("CW002", "proven_in_model"),
        ("CW005", "proven_in_model"),
        ("CW006", "inconclusive"),
        ("CW009", "candidate"),
    ] {
        assert!(
            findings
                .iter()
                .any(|finding| finding["rule"] == code && finding["status"] == status),
            "{findings:?}"
        );
    }
    let contract = findings
        .iter()
        .find(|finding| finding["rule_id"] == "published-port-contract")
        .unwrap();
    let sources = contract["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    assert!(
        sources
            .iter()
            .all(|source| source["path"] == "compose.yaml")
    );
    assert_ne!(sources[0]["line"], sources[1]["line"]);
    let sarif = scan("sarif");
    assert_eq!(sarif["version"], "2.1.0");
    let findings = sarif["runs"][0]["results"].as_array().unwrap();
    let contract = findings
        .iter()
        .find(|finding| finding["ruleId"] == "CW005")
        .unwrap();
    assert_eq!(contract["locations"].as_array().unwrap().len(), 2);
    assert!(findings.iter().any(|finding| {
        finding["ruleId"] == "CW002"
            && finding["kind"] == "fail"
            && finding["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
                == "settings%20example.py"
    }));
}

#[test]
fn git_diff_distinguishes_comment_only_changes_from_effective_values() {
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let fixture =
        Fixture(std::env::temp_dir().join(format!("cw-git-fixture-{}", std::process::id())));
    std::fs::create_dir(&fixture.0).unwrap();
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(&fixture.0)
            .args([
                "-c",
                "user.name=ConfigWitness Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    git(&["init", "-q"]);
    let commit = |message| {
        git(&["add", "-A"]);
        git(&["commit", "-qm", message]);
    };
    let fixture_env = fixture.0.join(".env.example");
    let base = "HOST_PORT=8080\nAPI_TOKEN=base-canary-token\n";
    let head = "HOST_PORT=9080\nAPI_TOKEN=head-canary-token\n";
    std::fs::write(&fixture_env, base).unwrap();
    std::fs::write(
        fixture.0.join("compose.yaml"),
        "services:\n  api:\n    environment:\n      PORT: ${HOST_PORT}\n",
    )
    .unwrap();
    std::fs::write(fixture.0.join("before.toml"), "option = true\n").unwrap();
    commit("base");
    std::fs::write(&fixture_env, format!("# documentation only\n{base}")).unwrap();
    commit("comment");
    std::fs::write(&fixture_env, head).unwrap();
    std::fs::rename(fixture.0.join("before.toml"), fixture.0.join("after.toml")).unwrap();
    std::fs::write(fixture.0.join("binary.json"), b"\x00\xff").unwrap();
    commit("behavior");
    std::fs::write(&fixture_env, "HOST_PORT=1234\n").unwrap();
    let dirty_state = git(&["status", "--porcelain"]);
    let diff = |base, head| {
        let result = Command::new(env!("CARGO_BIN_EXE_configwitness"))
            .current_dir(&fixture.0)
            .args(["diff", base, head, "--format", "json"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let json = String::from_utf8(result.stdout).unwrap();
        for forbidden in ["base-canary-token", "head-canary-token"] {
            assert!(!json.contains(forbidden));
        }
        serde_json::from_str::<serde_json::Value>(&json).unwrap()
    };
    let comments = diff("HEAD~2", "HEAD~1");
    assert_eq!(comments["syntax"][0]["path"], ".env.example");
    assert_eq!(comments["keys"].as_array().unwrap().len(), 1);
    assert_eq!(comments["keys"][0]["effective"], "inconclusive");
    let changed = diff("HEAD~1", "HEAD");
    let find = |name| {
        changed["keys"]
            .as_array()
            .unwrap()
            .iter()
            .find(|change| change["key"]["name"] == name)
            .unwrap()
    };
    assert_eq!(find("PORT")["effective"], "changed");
    assert_eq!(find("PORT")["head_value"]["value"]["value"], "9080");
    assert_eq!(
        find("HOST_PORT")["head_impact"]["nodes"][0]["key"]["name"],
        "PORT"
    );
    assert_eq!(find("API_TOKEN")["effective"], "inconclusive");
    assert!(
        changed["syntax"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| { item["previous_path"] == "before.toml" && item["path"] == "after.toml" })
    );
    assert!(
        changed["head_issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| {
                issue["path"] == "binary.json" && issue["kind"] == "unsupported_source"
            })
    );
    assert!(changed["syntax"].as_array().unwrap().iter().any(|item| {
        item["path"] == "binary.json" && item["binary"] == true && item["base_mode"] == "000000"
    }));
    assert_eq!(git(&["status", "--porcelain"]), dirty_state);
    let checkpoints = std::cell::Cell::new(0);
    let cancelled = configwitness_core::diff_git_with_rules_until(
        &fixture.0,
        "HEAD~1",
        "HEAD",
        &configwitness_core::Scenario::working_tree(),
        &[],
        &|| {
            checkpoints.set(checkpoints.get() + 1);
            checkpoints.get() >= 7
        },
    );
    assert!(matches!(
        cancelled,
        Err(configwitness_core::GitDiffError::Cancelled)
    ));
    assert_eq!(git(&["status", "--porcelain"]), dirty_state);
    assert_eq!(
        std::fs::read_to_string(fixture_env).unwrap(),
        "HOST_PORT=1234\n"
    );
}

#[test]
fn offline_demo_reports_the_embedded_fixture_without_the_synthetic_secret() {
    let binary = env!("CARGO_BIN_EXE_configwitness");
    let output = Command::new(binary)
        .args(["demo", "--format", "json"])
        .env_clear()
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/demo/cir.json")).unwrap();
    let actual: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(actual, expected);
    assert!(
        !String::from_utf8(output.stdout)
            .unwrap()
            .contains("unique-test-secret-7104")
    );
    let text = Command::new(binary).arg("demo").output().unwrap();
    assert!(text.status.success());
    assert!(String::from_utf8(text.stdout).unwrap().starts_with("DEMO"));
}

#[test]
fn doctor_reports_build_platform_without_scanning() {
    let output = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .arg("doctor")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "ConfigWitness {} ({}-{})\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::ARCH,
            std::env::consts::OS
        )
    );
}

#[test]
fn counterexamples_runs_the_embedded_domain_without_loading_a_workspace() {
    let output = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .args([
            "counterexamples",
            "--rule",
            "cache-or-fallback",
            "--max-results",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], "configwitness-witness/1");
    assert_eq!(report["synthetic"], true);
    assert_eq!(report["queries"][0]["status"], "sat");
    assert_eq!(report["queries"][0]["optimal"], true);
    assert_eq!(report["queries"][0]["witnesses"][0]["cost"], 2);
    assert_eq!(
        report["queries"][0]["witnesses"][0]["delta"][0]["key"]["name"],
        "CACHE_ENABLED"
    );
}

#[test]
fn report_and_coverage_are_redacted_and_replay_requires_opt_in() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let binary = env!("CARGO_BIN_EXE_configwitness");
    let html = Command::new(binary)
        .args([
            "report",
            "--root",
            fixture.to_str().unwrap(),
            "--format",
            "html",
        ])
        .output()
        .unwrap();
    assert!(html.status.success());
    let html = String::from_utf8(html.stdout).unwrap();
    assert!(html.contains("Content-Security-Policy"));
    assert!(html.contains("settings example.py"));
    assert!(!html.contains("workspace-example-canary"));
    let coverage = Command::new(binary)
        .args(["coverage", "--root", fixture.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(coverage.status.success());
    let coverage: serde_json::Value = serde_json::from_slice(&coverage.stdout).unwrap();
    assert!(coverage["observed_test_coverage"].is_null());
    assert_eq!(coverage["values"]["redacted"], 3);
    let replay = Command::new(binary)
        .args(["replay", "not-a-real-witness.json"])
        .output()
        .unwrap();
    assert!(replay.status.success());
    let replay: serde_json::Value = serde_json::from_slice(&replay.stdout).unwrap();
    assert_eq!(replay["status"], "not_run");
}

#[test]
fn mcp_exposes_read_only_tools_and_respects_workspace_allowlist() {
    use std::io::Write;
    use std::process::Stdio;
    let mut server = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let inputs = [
        serde_json::json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        serde_json::json!({"jsonrpc":"2.0","method":"tools/list","id":2}),
        serde_json::json!({"jsonrpc":"2.0","method":"tools/call","id":3,"params":{"name":"scan_config","arguments":{"workspace":"local"}}}),
        serde_json::json!({"jsonrpc":"2.0","method":"tools/call","id":4,"params":{"name":"scan_config","arguments":{"workspace":"demo"}}}),
        serde_json::json!({"jsonrpc":"2.0","method":"tools/call","id":5,"params":{"name":"explain_key","arguments":{"name":"PORT","scope":"service","owner":"api"}}}),
        serde_json::json!({"jsonrpc":"2.0","method":"tools/call","id":6,"params":{"name":"get_witness","arguments":{"rule_id":"cache-or-fallback"}}}),
    ];
    let mut input = server.stdin.take().unwrap();
    for message in inputs {
        writeln!(input, "{message}").unwrap();
    }
    drop(input);
    let output = server.wait_with_output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("workspace-example-canary"));
    let replies: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 6);
    assert!(
        replies[1]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tool| tool["annotations"]["readOnlyHint"] == true)
    );
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(
        replies[4]["result"]["structuredContent"]["matches"][0]["value"]["value"]["value"],
        "8080"
    );
    assert_eq!(replies[5]["result"]["structuredContent"]["status"], "sat");
}

#[test]
fn coverage_reports_declared_drift_and_observed_combinations_without_guessing() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let output = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .current_dir(&fixture)
        .args([
            "coverage",
            "--observations",
            "coverage-observations.json",
            "--compare-scenario",
            "scenario-testing.json",
            "--drift-policy",
            "drift-policy.json",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["observed_test_coverage"], 1);
    assert_eq!(report["observations"]["findings"][0]["rule"], "CW010");
    let drift = report["scenario_comparison"]["findings"]
        .as_array()
        .unwrap();
    assert_eq!(drift.len(), 2);
    assert_eq!(drift[0]["rule"], "CW008");
    assert_eq!(drift[0]["status"], "proven_in_model");
    assert_eq!(drift[1]["status"], "inconclusive");
}

#[test]
fn unsupported_command_is_a_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_configwitness"))
        .arg("unsupported-subcommand")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn text_output_names_keys_locations_and_plain_values() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/workspace");
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_configwitness"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let root = fixture.to_str().unwrap();
    let scan = run(&["scan", root]);
    for internal in [
        "ProvenInModel",
        "Inconclusive ·",
        "UnsupportedSource",
        "coverage issues.",
    ] {
        assert!(!scan.contains(internal), "{internal} in {scan}");
    }
    assert!(scan.contains("CW002 proven"), "{scan}");
    assert!(scan.contains("settings example.py:6"), "{scan}");
    assert!(scan.contains("app-settings:"), "{scan}");
    assert!(scan.contains("1 coverage issue"), "{scan}");
    let explain = run(&["explain", "PORT", "--root", root, "--scope", "service:api"]);
    assert!(explain.contains("service:api PORT = \"8080\""), "{explain}");
    assert!(!explain.contains("Known {"), "{explain}");
    assert!(
        explain.contains("  selected compose.yaml:5:13"),
        "{explain}"
    );
    let report = run(&["report", "--root", root, "--format", "markdown"]);
    assert!(
        !report.contains("ProvenInModel") && !report.contains("UnsupportedSource"),
        "{report}"
    );
    assert!(report.contains("proven"), "{report}");
}
