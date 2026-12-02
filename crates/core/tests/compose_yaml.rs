use confsequence_core::{ComposeYamlError, ConfigValue, RelativePath, Scalar, parse_compose_yaml};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn compose_tracks_fallback_controls_and_their_active_inputs() {
    let text = "services:\n  api:\n    environment:\n      ONLY: '${SOURCE:-${NESTED}}'\n      MIXED: '${SOURCE:-fallback}/${SOURCE}'\n";
    let path = RelativePath::new("compose.yaml").unwrap();
    let project = parse_compose_yaml(text, &path, &BTreeMap::new(), 4096).unwrap();
    let bindings = &project.services["api"].environment;
    assert_eq!(
        bindings["ONLY"].host_references,
        BTreeSet::from(["SOURCE".to_owned(), "NESTED".to_owned()])
    );
    assert_eq!(
        bindings["ONLY"].host_guards,
        BTreeSet::from(["SOURCE".to_owned()])
    );
    assert!(bindings["MIXED"].host_guards.is_empty());

    let host = BTreeMap::from([("SOURCE".to_owned(), string("selected"))]);
    let project = parse_compose_yaml(text, &path, &host, 4096).unwrap();
    let only = &project.services["api"].environment["ONLY"];
    assert_eq!(only.value, string("selected"));
    assert_eq!(only.host_references, BTreeSet::from(["SOURCE".to_owned()]));
}

#[test]
fn compose_container_environment_models_image_defaults_and_run_overrides() {
    use confsequence_core::{
        ComposeBinding, SourceSpan, UnknownReason, parse_dockerfile_env,
        resolve_container_environment,
    };
    let host = BTreeMap::new();
    let project = parse_compose_yaml(
        "services: {api: {env_file: [service.env], environment: {CW_VALUE: service, CW_EMPTY: '', CW_REMOVED: null}}}",
        &RelativePath::new("compose.yml").unwrap(), &host, 4096,
    ).unwrap();
    let files = BTreeMap::from([(
        RelativePath::new("service.env").unwrap(),
        Some("CW_VALUE=file\nCW_FROM_FILE=file\n"),
    )]);
    let service = project.services["api"]
        .resolve_environment(None, &files, &host, &BTreeSet::new(), 4096)
        .unwrap();
    let image = parse_dockerfile_env(
        "FROM scratch\nENV CW_VALUE=image CW_EMPTY=image CW_REMOVED=image CW_FROM_IMAGE=image\n",
        &RelativePath::new("Dockerfile").unwrap(),
        "0",
        &host,
        4096,
    )
    .unwrap();
    let run_source = SourceSpan::new("scenario.json", 0, 8, 1, 1).unwrap();
    let run = BTreeMap::from([
        (
            "CW_VALUE".into(),
            ComposeBinding {
                value: string("run"),
                source: run_source.clone(),
                shadowed: Vec::new(),
                host_references: BTreeSet::new(),
                host_guards: BTreeSet::new(),
                validation_inputs: Vec::new(),
            },
        ),
        (
            "CW_EMPTY".into(),
            ComposeBinding {
                value: ConfigValue::Missing {},
                source: run_source,
                shadowed: Vec::new(),
                host_references: BTreeSet::new(),
                host_guards: BTreeSet::new(),
                validation_inputs: Vec::new(),
            },
        ),
    ]);
    let baseline =
        resolve_container_environment(Some(&image), &service, &BTreeMap::new(), &BTreeSet::new());
    assert_eq!(baseline.value("CW_VALUE"), &string("service"));
    let resolved = resolve_container_environment(Some(&image), &service, &run, &BTreeSet::new());
    assert_eq!(resolved.value("CW_VALUE"), &string("run"));
    assert_eq!(resolved.bindings["CW_VALUE"].shadowed.len(), 3);
    assert_eq!(resolved.value("CW_EMPTY"), &string(""));
    assert_eq!(resolved.value("CW_REMOVED"), &ConfigValue::Missing {});
    assert_eq!(resolved.value("CW_FROM_IMAGE"), &string("image"));
    assert_eq!(resolved.value("CW_FROM_FILE"), &string("file"));
    assert_eq!(resolved.value("CW_UNKNOWN"), &ConfigValue::Missing {});
    assert_eq!(
        resolved.value("PATH"),
        &ConfigValue::Unknown {
            reason: UnknownReason::Unavailable
        }
    );
    let partial = resolve_container_environment(None, &service, &run, &BTreeSet::new());
    assert_eq!(
        partial.value("CW_UNKNOWN"),
        &ConfigValue::Unknown {
            reason: UnknownReason::Unavailable
        }
    );
    assert_eq!(partial.value("CW_REMOVED"), &ConfigValue::Missing {});
}

#[test]
fn compose_does_not_copy_sensitive_host_values_into_another_name() {
    let host = BTreeMap::from([("API_TOKEN".into(), string("host-token-canary"))]);
    let yaml = "services: {api: {environment: {PUBLIC_URL: 'https://example.invalid/${API_TOKEN}', API_PASSWORD: null}}}";
    let project = parse_compose_yaml(
        yaml,
        &RelativePath::new("compose.yml").unwrap(),
        &host,
        4096,
    )
    .unwrap();
    let service = &project.services["api"].environment;
    assert_eq!(service["PUBLIC_URL"].value, ConfigValue::Redacted {});
    assert_eq!(service["API_PASSWORD"].value, ConfigValue::Missing {});
    assert!(
        !serde_json::to_string(&project)
            .unwrap()
            .contains("host-token-canary")
    );
}

#[test]
fn later_env_file_metadata_replaces_a_duplicate_without_moving_it() {
    let a = RelativePath::new("base.yml").unwrap();
    let b = RelativePath::new("override.yml").unwrap();
    let model = confsequence_core::parse_compose_files(
        &[
            (&a, "services: {api: {env_file: [a.env, b.env]}}"),
            (
                &b,
                "services: {api: {env_file: [{path: a.env, format: raw}]}}",
            ),
        ],
        &BTreeMap::new(),
        4096,
    )
    .unwrap();
    let service = &model.services["api"];
    let a_env = RelativePath::new("a.env").unwrap();
    let b_env = RelativePath::new("b.env").unwrap();
    assert_eq!(service.env_files.len(), 2);
    assert_eq!(service.env_files[0].path, a_env);
    assert!(service.env_files[0].raw);
    assert_eq!(service.env_files[0].source.path, b);
    let blobs = BTreeMap::from([
        (a_env, Some("VALUE=first\nLITERAL='${VALUE}'\n")),
        (b_env, Some("VALUE=second\n")),
    ]);
    let result = service
        .resolve_environment(None, &blobs, &BTreeMap::new(), &BTreeSet::new(), 4096)
        .unwrap();
    assert_eq!(result["VALUE"].value, string("second"));
    assert_eq!(result["LITERAL"].value, string("'${VALUE}'"));
}

#[test]
fn long_ports_merge_by_ip_target_published_and_protocol() {
    let base = RelativePath::new("base.yml").unwrap();
    let layer = RelativePath::new("override.yml").unwrap();
    let first = "services: {api: {ports: [{target: 8080, published: \"9090\", name: former}, {target: 5353, published: \"8053-8055\", protocol: udp, host_ip: \"127.0.0.1\"}]}}";
    let last = "services: {api: {ports: [{target: 8080, published: \"9090\", name: current, app_protocol: http}, {target: 8080, published: \"9090\", protocol: udp}, {target: 8080, published: \"9090\", host_ip: \"127.0.0.1\"}]}}";
    let doc = confsequence_core::parse_compose_files(
        &[(&base, first), (&layer, last)],
        &BTreeMap::new(),
        4096,
    )
    .unwrap();
    let ports = &doc.services["api"].ports;
    let json = serde_json::to_value(ports).unwrap();
    assert_eq!(ports.len(), 4);
    assert_eq!(json[0]["name"], "current");
    assert_eq!(json[0]["app_protocol"], "http");
    assert_eq!(ports[0].source.path, layer);
    assert_eq!(ports[1].published, Some(8053));
    assert_eq!(json[1]["published_end"], 8055);
    assert_eq!(json[2]["protocol"], "udp");
    assert_eq!(json[3]["host_ip"], "127.0.0.1");
    let invalid = "services: {api: {ports: [{target: 80, published: \"9000-8000\"}]}}";
    assert!(parse_compose_yaml(invalid, &base, &BTreeMap::new(), 4096).is_err());
}

#[test]
fn raw_env_import_keeps_literals_and_only_inherits_bare_keys() {
    let yaml = "services: {api: {env_file: [{path: raw.env, format: raw}]}}";
    let env_path = RelativePath::new("raw.env").unwrap();
    let source = "\u{feff}  # raw fixture\r\n  VALUE=  \"${HOST}\" # literal  \r\nINHERITED\r\nEMPTY=\r\nTOKEN=raw-canary\r\nABSENT";
    let host = BTreeMap::from([("INHERITED".into(), string("host"))]);
    let project = parse_compose_yaml(
        yaml,
        &RelativePath::new("compose.yaml").unwrap(),
        &host,
        4096,
    )
    .unwrap();
    let api = &project.services["api"];
    let files = BTreeMap::from([(env_path.clone(), Some(source))]);
    let values = api
        .resolve_environment(None, &files, &host, &BTreeSet::new(), 4096)
        .unwrap();
    assert_eq!(values["VALUE"].value, string("  \"${HOST}\" # literal  "));
    assert_eq!(values["VALUE"].source.line_column(), (2, 3));
    assert_eq!(values["INHERITED"].value, string("host"));
    assert_eq!(values["EMPTY"].value, string(""));
    assert_eq!(values["TOKEN"].value, ConfigValue::Redacted {});
    assert!(!values.contains_key("ABSENT"));
    let malformed = BTreeMap::from([(env_path, Some("BAD KEY=private-value"))]);
    assert!(matches!(
        api.resolve_environment(None, &malformed, &host, &BTreeSet::new(), 4096),
        Err(ComposeYamlError::EnvFileInvalid(_))
    ));
}

#[test]
fn compose_applies_supplied_env_files_with_precedence_and_sources() {
    let source = RelativePath::new("cfg/compose.yaml").unwrap();
    let base = RelativePath::new("cfg").unwrap();
    let first = RelativePath::new("cfg/one.env").unwrap();
    let second = RelativePath::new("cfg/two.env").unwrap();
    let absent = RelativePath::new("cfg/optional.env").unwrap();
    let yaml = concat!(
        "services:\n  api:\n    environment: {PORT: '8080'}\n",
        "    env_file: [one.env, two.env, {path: optional.env, required: false}]\n",
    );
    let project = parse_compose_yaml(yaml, &source, &BTreeMap::new(), 4096).unwrap();
    let service = &project.services["api"];
    let files = BTreeMap::from([
        (first, Some("PORT=9000\nORDER=first\nEARLY=initial\n")),
        (
            second.clone(),
            Some("PORT=9001\nORDER=second\nFROM_PRIOR=${EARLY}\nFROM_SERVICE=${PORT}\n"),
        ),
        (absent.clone(), None),
    ]);
    let values = service
        .resolve_environment(
            Some(&base),
            &files,
            &BTreeMap::new(),
            &BTreeSet::new(),
            4096,
        )
        .unwrap();
    assert_eq!(values["PORT"].value, string("8080"));
    assert_eq!(values["PORT"].shadowed.len(), 2);
    assert_eq!(values["ORDER"].value, string("second"));
    assert_eq!(values["ORDER"].source.path, second);
    assert_eq!(values["FROM_PRIOR"].value, string("initial"));
    assert_eq!(values["FROM_SERVICE"].value, string("8080"));
    let mut unobserved = files;
    unobserved.remove(&absent);
    assert!(matches!(
        service.resolve_environment(Some(&base), &unobserved, &BTreeMap::new(), &BTreeSet::new(), 4096),
        Err(ComposeYamlError::EnvFileUnavailable(path)) if path == absent
    ));
}

#[test]
fn compose_profile_selection_keeps_unprofiled_services_and_can_enable_all() {
    let path = RelativePath::new("compose.yaml").unwrap();
    let src = "services: {api: {}, debug: {profiles: [debug]}, admin: {profiles: [admin]}}";
    let result = parse_compose_yaml(src, &path, &BTreeMap::new(), 4096).unwrap();
    let active = |profiles: BTreeSet<String>| {
        result
            .services
            .iter()
            .filter_map(|(name, service)| {
                service
                    .enabled_by_profiles(&profiles)
                    .then_some(name.as_str())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(active(BTreeSet::new()), ["api"]);
    assert_eq!(active(BTreeSet::from(["debug".into()])), ["api", "debug"]);
    assert_eq!(
        active(BTreeSet::from(["*".into()])),
        ["admin", "api", "debug"]
    );
}

#[test]
fn compose_env_file_metadata_preserves_order_and_requires_safe_paths() {
    let path = RelativePath::new("compose.yaml").unwrap();
    let src = "services:\n  api:\n    env_file:\n      - one.env\n      - path: cfg/two.env\n        required: false\n        format: raw\n";
    let result = parse_compose_yaml(src, &path, &BTreeMap::new(), 4096).unwrap();
    let refs = &result.services["api"].env_files;
    assert_eq!(refs[0].path.as_str(), "one.env");
    assert!(refs[0].required);
    assert!(!refs[0].raw);
    assert_eq!(refs[1].path.as_str(), "cfg/two.env");
    assert!(!refs[1].required);
    assert!(refs[1].raw);
    assert!(result.services["api"].coverage_gaps.is_empty());
    for invalid in ["../out.env", "C:/secrets.env", "/private/vars.env"] {
        let bad = format!("services: {{api: {{env_file: '{invalid}'}}}}");
        assert!(parse_compose_yaml(&bad, &path, &BTreeMap::new(), 4096).is_err());
    }
}

#[test]
fn resolve_supplied_env_file_reports_expansion_limit() {
    let path = RelativePath::new("compose.yaml").unwrap();
    let file = RelativePath::new("data.env").unwrap();
    let host = BTreeMap::from([("SEED".to_owned(), string("abcdefghijklmnopqrst"))]);
    let project = parse_compose_yaml(
        "services: {api: {env_file: [data.env]}}",
        &path,
        &host,
        4096,
    )
    .unwrap();
    let inputs = BTreeMap::from([(file, Some("OUTPUT=${SEED}${SEED}\n"))]);
    assert!(matches!(
        project.services["api"].resolve_environment(None, &inputs, &host, &BTreeSet::new(), 32),
        Err(ComposeYamlError::Limit)
    ));
}

#[test]
fn compose_interpolates_each_document_before_merging_environment() {
    use confsequence_core::parse_compose_files;
    let base = RelativePath::new("base.yaml").unwrap();
    let override_file = RelativePath::new("override.yaml").unwrap();
    let host = BTreeMap::new();
    let broken = "services: {api: {environment: {PORT: '${REQUIRED:?required}'}}}";
    let replacement = "services: {api: {environment: {PORT: '8081'}, ports: ['9090:8080']}}";
    assert!(matches!(
        parse_compose_files(
            &[(&base, broken), (&override_file, replacement)],
            &host,
            4096
        ),
        Err(ComposeYamlError::RequiredHostInput { name, source })
            if name == "REQUIRED" && source.path == base
    ));
    let base_yaml =
        "services: {api: {environment: {PORT: '8080', KEEP: 'yes'}, ports: ['9090:8080']}}";
    let result = parse_compose_files(
        &[(&base, base_yaml), (&override_file, replacement)],
        &host,
        4096,
    )
    .unwrap();
    let api = &result.services["api"];
    assert_eq!(api.environment["PORT"].value, string("8081"));
    assert_eq!(api.environment["KEEP"].value, string("yes"));
    assert_eq!(api.environment["PORT"].shadowed[0].path, base);
    assert_eq!(api.environment["PORT"].source.path, override_file);
    assert_eq!(api.ports.len(), 1);
}

fn string(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.to_owned()),
    }
}

#[test]
fn compose_yaml_keeps_host_and_container_values_and_port_roles_separate() {
    let path = RelativePath::new("compose.yaml").unwrap();
    let host = BTreeMap::from([
        ("HOST_PORT".into(), string("9090")),
        ("ONLY_HOST".into(), string("never injected")),
    ]);
    let input = concat!(
        "# 中文\n",
        "services:\n",
        "  api:\n",
        "    image: example:latest\n",
        "    environment:\n",
        "      PORT: \"${APP_PORT:-8080}\"\n",
        "      API_TOKEN: synthetic-oracle-secret\n",
        "      FROM_HOST: null\n",
        "    ports: [\"${HOST_PORT}:8080\"]\n",
        "  worker:\n",
        "    environment: [PORT=7777, ONLY_HOST]\n",
    );
    let out = parse_compose_yaml(input, &path, &host, 4096).unwrap();
    let api = &out.services["api"];
    assert_eq!(api.environment["PORT"].value, string("8080"));
    assert_eq!(api.environment["API_TOKEN"].value, ConfigValue::Redacted {});
    assert_eq!(api.environment["FROM_HOST"].value, ConfigValue::Missing {});
    assert!(!api.environment.contains_key("ONLY_HOST"));
    assert_eq!(api.ports[0].published, Some(9090));
    assert_eq!(api.ports[0].target, 8080);
    let source = api.environment["PORT"].source.bytes();
    assert_eq!(
        &input[source.start as usize..source.end as usize],
        r#""${APP_PORT:-8080}""#
    );
    assert_eq!(
        out.services["worker"].environment["PORT"].value,
        string("7777")
    );
    assert_eq!(
        out.services["worker"].environment["ONLY_HOST"].value,
        string("never injected")
    );
    assert!(
        !serde_json::to_string(&out)
            .unwrap()
            .contains("synthetic-oracle-secret")
    );
}

#[test]
fn compose_yaml_rejects_unknown_hidden_structure_and_bounds_input() {
    let path = RelativePath::new("compose.yaml").unwrap();
    for input in [
        "services: {api: {environment: {A: one, A: two}}}",
        "services: {api: {environment: !reset {A: one}}}",
        "services: {api: {extends: remote-service}}",
        "include: [unknown.yaml]\nservices: {api: {}}",
        "services: {api: {}}\n---\nservices: {worker: {}}",
    ] {
        assert!(
            parse_compose_yaml(input, &path, &BTreeMap::new(), 4096).is_err(),
            "{input}"
        );
    }
    assert!(matches!(
        parse_compose_yaml("services: {}", &path, &BTreeMap::new(), 2),
        Err(ComposeYamlError::Limit)
    ));
    let too_deep = format!("{}0{}", "[".repeat(100), "]".repeat(100));
    assert!(matches!(
        parse_compose_yaml(&too_deep, &path, &BTreeMap::new(), 4096),
        Err(ComposeYamlError::Limit)
    ));
}

// Real projects (getsentry/self-hosted, langgenius/dify, netbox-docker,
// appwrite) share settings through anchors and merge keys; before 2026-11-30
// every such file was Unsupported as a whole.
#[test]
fn compose_anchors_aliases_and_merge_keys() {
    let text = "x-env: &env\n  SHARED: one\n  OVERRIDE: base\nx-more: &more\n  SHARED: two\n  EXTRA: more\nx-restart: &restart unless-stopped\nservices:\n  api:\n    restart: *restart\n    environment:\n      <<: [*env, *more]\n      OVERRIDE: local\n  worker:\n    environment: *env\n";
    let path = RelativePath::new("compose.yaml").unwrap();
    let project = parse_compose_yaml(text, &path, &BTreeMap::new(), 4096).unwrap();
    let api = &project.services["api"].environment;
    assert_eq!(
        api["OVERRIDE"].value,
        string("local"),
        "explicit keys win over merged ones"
    );
    assert_eq!(
        api["SHARED"].value,
        string("one"),
        "the earlier merged mapping wins"
    );
    assert_eq!(api["EXTRA"].value, string("more"));
    assert_eq!(
        project.services["worker"].environment["SHARED"].value,
        string("one")
    );
}

#[test]
fn compose_alias_expansion_is_bounded() {
    // Each level doubles the previous one: 2^20 nodes after expansion.
    let mut text = String::from("x-a0: &a0 [x, x]\n");
    for level in 1..=20 {
        text.push_str(&format!(
            "x-a{level}: &a{level} [*a{}, *a{}]\n",
            level - 1,
            level - 1
        ));
    }
    text.push_str("services:\n  api:\n    image: x\n");
    let path = RelativePath::new("compose.yaml").unwrap();
    assert_eq!(
        parse_compose_yaml(&text, &path, &BTreeMap::new(), 1024 * 1024).err(),
        Some(ComposeYamlError::Limit)
    );
}

#[test]
fn compose_unknown_alias_and_tags_stay_rejected() {
    let path = RelativePath::new("compose.yaml").unwrap();
    for text in [
        "services:\n  api:\n    environment: *missing\n",
        "services:\n  api:\n    environment: !reset {}\n",
        "x-a: &a scalar\nservices:\n  api:\n    environment:\n      <<: *a\n",
    ] {
        assert!(
            parse_compose_yaml(text, &path, &BTreeMap::new(), 4096).is_err(),
            "{text}"
        );
    }
}

// supabase/supabase's imgproxy service sets `IMGPROXY_MAX_SRC_RESOLUTION: 16.8`.
// Compose formats such plain numbers and booleans with Go rules that are not
// modelled, so that one binding is Unknown and the rest of the file is read.
#[test]
fn compose_plain_numbers_and_booleans_are_unknown_bindings_not_file_failures() {
    use confsequence_core::UnknownReason;
    let text = "services:\n  api:\n    environment:\n      RATIO: 16.8\n      FLAG: true\n      COUNT: 52428800\n      NAME: api\n";
    let path = RelativePath::new("compose.yaml").unwrap();
    let project = parse_compose_yaml(text, &path, &BTreeMap::new(), 4096).unwrap();
    let env = &project.services["api"].environment;
    let unknown = ConfigValue::Unknown {
        reason: UnknownReason::Unsupported,
    };
    assert_eq!(env["RATIO"].value, unknown);
    assert_eq!(env["FLAG"].value, unknown);
    assert_eq!(env["COUNT"].value, string("52428800"));
    assert_eq!(env["NAME"].value, string("api"));
}

// langgenius/dify's elasticsearch service sets `cluster.name` and similar
// dotted names, which pinned Compose 2.40.3 passes through unchanged.
#[test]
fn compose_accepts_dotted_and_dashed_container_names() {
    let text = "services:\n  es:\n    environment:\n      cluster.name: c1\n      my-key: v\n  li:\n    environment:\n      - node.name=n0\n";
    let path = RelativePath::new("compose.yaml").unwrap();
    let project = parse_compose_yaml(text, &path, &BTreeMap::new(), 4096).unwrap();
    assert_eq!(
        project.services["es"].environment["cluster.name"].value,
        string("c1")
    );
    assert_eq!(
        project.services["es"].environment["my-key"].value,
        string("v")
    );
    assert_eq!(
        project.services["li"].environment["node.name"].value,
        string("n0")
    );
    for bad in [
        "services: {api: {environment: {'a b': x}}}",
        "services: {api: {environment: ['=x']}}",
    ] {
        assert!(
            parse_compose_yaml(bad, &path, &BTreeMap::new(), 4096).is_err(),
            "{bad}"
        );
    }
}
