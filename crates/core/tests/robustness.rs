use configwitness_core::{
    CoverageEvidence, RelativePath, SourceSpan, StructuralFormat, parse_compose_dotenv,
    parse_compose_yaml, parse_dockerfile_env, parse_python_env, parse_structure,
};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn bounded_parsers_survive_seeded_malformed_unicode_and_boundary_inputs() {
    let path = RelativePath::new("synthetic.txt").unwrap();
    let alphabet = [
        "=", "{", "}", "[", "]", ":", "\\", "\n", "\r", "a", "\"", "'", "$", ";", "#", "\0", "*",
        "&", "🧪", "é", " ", "0", ".",
    ];
    let mut state = 0x413c_a8f2u32;
    let empty = BTreeMap::new();
    let secrets = BTreeSet::new();
    for length in 0..256 {
        let mut input = String::new();
        for _ in 0..length {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            input.push_str(alphabet[((state >> 8) as usize) % alphabet.len()]);
        }
        let _ = parse_compose_dotenv(&input, &path, &empty, &secrets, 4096);
        let _ = parse_compose_yaml(&input, &path, &empty, 4096);
        let _ = parse_dockerfile_env(&input, &path, "final", &empty, 4096);
        let _ = parse_python_env(&input, &path, 4096);
        let _ = CoverageEvidence::parse_junit_plan(JUNIT_PLAN, &input, "synthetic.txt");
        for format in [
            StructuralFormat::Json,
            StructuralFormat::Yaml,
            StructuralFormat::Toml,
        ] {
            let _ = parse_structure(format, &input, &path, 4096);
        }
    }
}

#[test]
fn parser_source_spans_slice_the_original_utf8_input() {
    let path = RelativePath::new("synthetic.txt").unwrap();
    let empty = BTreeMap::new();
    let secrets = BTreeSet::new();

    let check = |input: &str, span: &SourceSpan| {
        let bytes = span.bytes();
        assert_eq!(span.path, path);
        assert!(
            input
                .get(bytes.start as usize..bytes.end as usize)
                .is_some(),
            "invalid source range {bytes:?} in {input:?}"
        );
    };

    vary_seed(
        "compose-dotenv",
        "TITLE='測試🧪'\r\nOTHER=\"${TITLE}\"\r\n",
        |input| {
            let Ok(document) = parse_compose_dotenv(input, &path, &empty, &secrets, 4096) else {
                return 0;
            };
            for span in document
                .bindings
                .iter()
                .map(|binding| &binding.source)
                .chain(&document.issues)
            {
                check(input, span);
            }
            document.bindings.len()
        },
    );
    vary_seed(
        "compose-yaml",
        "services:\r\n  app:\r\n    environment:\r\n      TITLE: '測試🧪'\r\n    ports: ['8080:80']\r\n    env_file: sample.env\r\n",
        |input| {
            let Ok(document) = parse_compose_yaml(input, &path, &empty, 4096) else {
                return 0;
            };
            let mut count = 0;
            for service in document.services.values() {
                for binding in service.environment.values() {
                    check(input, &binding.source);
                    for span in &binding.shadowed {
                        check(input, span);
                    }
                    for (_, span) in &binding.validation_inputs {
                        check(input, span);
                    }
                }
                for port in &service.ports {
                    check(input, &port.source);
                }
                for file in &service.env_files {
                    check(input, &file.source);
                }
                count += service.environment.len() + service.ports.len() + service.env_files.len();
            }
            count
        },
    );
    vary_seed(
        "dockerfile",
        "FROM scratch AS final\r\nENV TITLE='測試🧪' \\\r\n  PORT=80\r\n",
        |input| {
            let Ok(document) = parse_dockerfile_env(input, &path, "final", &empty, 4096) else {
                return 0;
            };
            for binding in document.environment.values() {
                check(input, &binding.source);
            }
            document.environment.len()
        },
    );
    vary_seed(
        "python-env",
        "import os\r\ntitle = os.getenv('TITLE', '測試🧪')\r\n",
        |input| {
            let Ok(document) = parse_python_env(input, &path, 4096) else {
                return 0;
            };
            for read in &document.reads {
                check(input, &read.source);
                if let Some(guard) = &read.guard {
                    check(input, &guard.condition_source);
                }
            }
            for span in &document.coverage_gaps {
                check(input, span);
            }
            for class in &document.settings {
                for field in &class.fields {
                    check(input, &field.source);
                }
                for span in &class.coverage_gaps {
                    check(input, span);
                }
            }
            document.reads.len()
        },
    );
    for (name, format, seed) in [
        (
            "json",
            StructuralFormat::Json,
            "{\r\n  \"測試\": [\"🧪\", true]\r\n}\r\n",
        ),
        ("yaml", StructuralFormat::Yaml, "測試: ['🧪', true]\r\n"),
        (
            "toml",
            StructuralFormat::Toml,
            "[settings]\r\ntitle = '測試🧪'\r\n",
        ),
    ] {
        vary_seed(name, seed, |input| {
            let Ok(document) = parse_structure(format, input, &path, 4096) else {
                return 0;
            };
            let mut count = 0;
            for span in document
                .nodes
                .iter()
                .filter_map(|node| node.source.as_ref())
            {
                check(input, span);
                count += 1;
            }
            count
        });
    }
    vary_seed(
        "junit",
        "<?xml version=\"1.0\"?>\r\n<testsuite name=\"t\"><testcase classname=\"t\" name=\"ok\"/>\r\n<testcase name=\"skip\"><skipped message=\"\u{1f9ea} &amp; x\"/></testcase><!-- c --></testsuite>\r\n",
        |input| {
            let Ok((evidence, _)) =
                CoverageEvidence::parse_junit_plan(JUNIT_PLAN, input, "synthetic.txt")
            else {
                return 0;
            };
            let mut count = 0;
            for span in evidence
                .observations
                .iter()
                .flatten()
                .filter_map(|item| item.source.as_ref())
            {
                check(input, span);
                count += 1;
            }
            count
        },
    );
}

const JUNIT_PLAN: &[u8] = br#"{"schema_version":"configwitness-coverage-evidence/1","scenario_id":"workspace","expected":["t.ok"],"complete":true}"#;

fn vary_seed(name: &str, seed: &str, check_spans: impl Fn(&str) -> usize) {
    assert!(check_spans(seed) > 0, "seed produced no spans: {seed:?}");
    for (start, character) in seed.char_indices() {
        let end = start + character.len_utf8();
        for replacement in ["", "\n", "'", "é", "🧪"] {
            let mut input = seed.to_owned();
            input.replace_range(start..end, replacement);
            check_spans(&input);
        }
    }

    let Ok(rounds) = std::env::var("CW_PARSER_MUTATION_ROUNDS") else {
        return;
    };
    let rounds: usize = rounds.parse().expect("round count must be an integer");
    assert!(
        (1..=100_000).contains(&rounds),
        "round count outside test budget"
    );
    let seed_state = 0x19f4_1a07_c10d_0927u64;
    let mut state = seed_state;
    let mut select = |limit: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 32) as usize % limit
    };
    let replacements = [
        "", "\n", "\r\n", "'", "\"", ":", "=", "_", "é", "🧪", "{}", "[]",
    ];
    let mut with_spans = 0;
    for _ in 0..rounds {
        let mut input = seed.to_owned();
        for _ in 0..1 + select(4) {
            let mut offsets: Vec<_> = input.char_indices().map(|(offset, _)| offset).collect();
            offsets.push(input.len());
            let start = select(offsets.len());
            let end = (start + select(2)).min(offsets.len() - 1);
            input.replace_range(
                offsets[start]..offsets[end],
                replacements[select(replacements.len())],
            );
        }
        with_spans += usize::from(check_spans(&input) > 0);
    }
    println!("parser_mutation {name} {seed_state:016x} {rounds} {with_spans}");
}

#[cfg(unix)]
#[test]
fn scanner_and_control_input_never_follow_an_outside_link() {
    use configwitness_core::{Scenario, read_control_file, scan_workspace};
    use std::{fs, os::unix::fs::symlink, path::PathBuf};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let root =
        Scratch(std::env::temp_dir().join(format!("cw-no-follow-test-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    let chosen = root.0.join("chosen");
    let outside = root.0.join("outside");
    fs::create_dir(&chosen).unwrap();
    fs::create_dir(&outside).unwrap();
    let secret = outside.join(".env.example");
    fs::write(&secret, "OUTSIDE_CANARY=excluded-synthetic-content\n").unwrap();
    let sample_link = chosen.join(".env.example");
    symlink(&secret, &sample_link).unwrap();
    symlink(&outside, chosen.join("nested")).unwrap();
    let report = scan_workspace(&chosen, &Scenario::working_tree()).unwrap();
    assert!(report.files.is_empty());
    assert!(report.example_environment.is_none());
    assert!(read_control_file(&sample_link, 4096).is_err());
}

#[cfg(windows)]
#[test]
fn scanner_keeps_directory_junctions_outside_the_workspace() {
    use configwitness_core::{Scenario, WorkspaceError, scan_workspace};
    use std::{fs, path::PathBuf, process::Command};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir(self.0.join("chosen/nested"));
            let _ = fs::remove_dir(self.0.join("chosen"));
            let _ = fs::remove_file(self.0.join("outside/.env.example"));
            let _ = fs::remove_dir(self.0.join("outside"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    let root = std::env::temp_dir().join(format!("cw-junction-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = Scratch(root);
    let chosen = root.0.join("chosen");
    let outside = root.0.join("outside");
    fs::create_dir(&chosen).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join(".env.example"), "OUTSIDE_CANARY=synthetic\n").unwrap();

    let result = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path $env:CW_TEST_JUNCTION -Target $env:CW_TEST_JUNCTION_TARGET | Out-Null",
        ])
        .env("CW_TEST_JUNCTION", chosen.join("nested"))
        .env("CW_TEST_JUNCTION_TARGET", &outside)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "junction creation failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read_to_string(chosen.join("nested/.env.example")).unwrap(),
        "OUTSIDE_CANARY=synthetic\n"
    );

    let mut scenario = Scenario::working_tree();
    let report = scan_workspace(&chosen, &scenario).unwrap();
    assert!(report.files.is_empty());
    assert!(report.example_environment.is_none());

    scenario.root = Some(RelativePath::new("nested").unwrap());
    assert!(matches!(
        scan_workspace(&chosen, &scenario),
        Err(WorkspaceError::RootUnavailable)
    ));
}
