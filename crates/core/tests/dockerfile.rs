use configwitness_core::{
    ConfigValue, DockerfileError, RelativePath, Scalar, UnknownReason, parse_dockerfile_env,
};
use std::collections::BTreeMap;

fn known(value: &str) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::String(value.to_owned()),
    }
}

#[test]
fn dockerfile_uses_named_stage_env_and_prior_instruction_state() {
    let input = concat!(
        "FROM scratch AS base\r\n",
        "ARG BUILD_PORT=80\r\n",
        "ENV PORT=${BUILD_PORT} TITLE=\"Fixture app\"\r\n",
        "ENV PORT=8000 OLD_PORT=$PORT QUOTED='$PORT'\r\n",
        "FROM base AS app\r\n",
        "ENV FINAL=$PORT\r\n",
        "FROM scratch AS unrelated\r\n",
        "ENV FINAL=unrelated\r\n",
    );
    let file = RelativePath::new("Dockerfile").unwrap();
    let args = BTreeMap::from([("BUILD_PORT".into(), known("8080"))]);
    let output = parse_dockerfile_env(input, &file, "app", &args, 4096).unwrap();
    assert!(output.base_environment_complete);
    assert_eq!(output.environment["TITLE"].value, known("Fixture app"));
    assert_eq!(output.environment["OLD_PORT"].value, known("8080"));
    assert_eq!(output.environment["QUOTED"].value, known("$PORT"));
    assert_eq!(output.environment["FINAL"].value, known("8000"));
    assert_eq!(output.environment["OLD_PORT"].source.line_column(), (4, 15));
    let span = output.environment["OLD_PORT"].source.bytes();
    assert_eq!(
        &input[span.start as usize..span.end as usize],
        "OLD_PORT=$PORT"
    );
}

#[test]
fn dockerfile_redeclares_global_arguments_without_exposing_unconsumed_values() {
    let file = RelativePath::new("Dockerfile").unwrap();
    let input = concat!(
        "ARG MODE=base\n",
        "ARG LABEL=${MODE}-label\n",
        "FROM scratch AS parent\n",
        "ENV UNCONSUMED=${MODE:-absent}\n",
        "ARG LABEL\n",
        "ENV COPIED=$LABEL\n",
        "FROM parent AS child\n",
        "ENV INHERITED=$COPIED\n",
        "FROM scratch AS other\n",
        "ENV UNRELATED=${LABEL:-absent}\n",
    );
    let args = BTreeMap::from([("MODE".to_owned(), known("override"))]);
    let child = parse_dockerfile_env(input, &file, "child", &args, 4096).unwrap();
    assert_eq!(child.environment["UNCONSUMED"].value, known("absent"));
    assert_eq!(
        child.environment["INHERITED"].value,
        known("override-label")
    );
    assert!(!child.environment.contains_key("MODE"));
    let other = parse_dockerfile_env(input, &file, "other", &args, 4096).unwrap();
    assert_eq!(other.environment["UNRELATED"].value, known("absent"));
}

#[test]
fn dockerfile_preserves_unknown_image_and_masks_secrets() {
    let file = RelativePath::new("Dockerfile").unwrap();
    let input = "FROM base:tag\nENV PORT=$MISSING TOKEN=synthetic-canary COPY_TOKEN=$TOKEN";
    let output = parse_dockerfile_env(input, &file, "0", &BTreeMap::new(), 4096).unwrap();
    assert!(!output.base_environment_complete);
    assert_eq!(
        output.environment["PORT"].value,
        ConfigValue::Unknown {
            reason: UnknownReason::Unavailable
        }
    );
    assert_eq!(output.environment["TOKEN"].value, ConfigValue::Redacted {});
    assert_eq!(
        output.environment["COPY_TOKEN"].value,
        ConfigValue::Redacted {}
    );
    assert!(
        !serde_json::to_string(&output)
            .unwrap()
            .contains("synthetic-canary")
    );
}

#[test]
fn dockerfile_rejects_unmodelled_statement_boundaries() {
    let file = RelativePath::new("Dockerfile").unwrap();
    for input in [
        "FROM scratch\nRUN <<EOF\nENV FALSE_FIXTURE=1\nEOF\n",
        "FROM scratch\nRUN echo x \\\nENV FALSE_FIXTURE=1\n",
        "# escape=`\nFROM scratch\n",
    ] {
        assert!(matches!(
            parse_dockerfile_env(input, &file, "0", &BTreeMap::new(), 4096),
            Err(DockerfileError::UnsupportedStatement { .. })
        ));
    }
}

#[test]
fn dockerfile_env_continuations_keep_token_coordinates_and_skip_comments() {
    let file = RelativePath::new("Dockerfile").unwrap();
    let input = concat!(
        "FROM scratch\r\n",
        "ENV FIRST=one \\\r\n",
        "  # skipped Dockerfile comment\r\n",
        "  SECOND=\"two \\\r\n",
        "three\" THIRD=4\r\n",
    );
    let env = parse_dockerfile_env(input, &file, "0", &BTreeMap::new(), 4096).unwrap();
    assert_eq!(env.environment["SECOND"].value, known("two three"));
    let second = &env.environment["SECOND"].source;
    assert_eq!(second.line_column(), (4, 3));
    let span = second.bytes();
    assert_eq!(
        &input[span.start as usize..span.end as usize],
        "SECOND=\"two \\\r\nthree\""
    );
    assert_eq!(env.environment["THIRD"].source.line_column(), (5, 8));
    let incomplete = "FROM scratch\nENV KEY=one \\";
    assert!(parse_dockerfile_env(incomplete, &file, "0", &BTreeMap::new(), 4096).is_err());
}

#[test]
fn dockerfile_expands_known_concatenation_defaults_and_dollar_escapes() {
    let path = RelativePath::new("Dockerfile").unwrap();
    let input = concat!(
        "FROM scratch\n",
        "ENV HOST=example.invalid PORT=8080 API_TOKEN=canary\n",
        "ENV URL=\"https://${HOST}:${PORT}/${UNSET:-ready}\" ",
        "TEXT=\"\\$HOST is literal\" ",
        "SENSITIVE=\"before-$API_TOKEN\" ",
        "ESCAPED=two\\ words UNSUPPORTED=${HOST#example}\n",
    );
    let env = parse_dockerfile_env(input, &path, "0", &BTreeMap::new(), 4096).unwrap();
    assert_eq!(
        env.environment["URL"].value,
        known("https://example.invalid:8080/ready")
    );
    assert_eq!(env.environment["TEXT"].value, known("$HOST is literal"));
    assert_eq!(env.environment["SENSITIVE"].value, ConfigValue::Redacted {});
    assert_eq!(env.environment["ESCAPED"].value, known("two words"));
    assert_eq!(
        env.environment["UNSUPPORTED"].value,
        ConfigValue::Unknown {
            reason: UnknownReason::Unsupported
        }
    );
}
