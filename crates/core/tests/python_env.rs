use configwitness_core::{
    ConfigValue, PythonCast, PythonReadKind, RelativePath, Scalar, UnknownReason, parse_python_env,
};

#[test]
fn function_reads_keep_lexical_scope_and_do_not_inherit_local_aliases() {
    let path = RelativePath::new("app.py").unwrap();
    let input = concat!(
        "def api(int):\n",
        "    import os as scoped\n",
        "    flag = scoped.getenv('FLAG')\n",
        "    if flag:\n",
        "        value = scoped.environ['GUARDED']\n",
        "    return scoped.getenv('RETURNED')\n",
        "def unrelated(scoped):\n",
        "    return scoped.getenv('PARAMETER')\n",
        "out = scoped.getenv('LEAKED_SCOPE')\n",
    );
    let doc = parse_python_env(input, &path, 4096).unwrap();
    assert_eq!(
        doc.reads
            .iter()
            .map(|read| read.key.as_deref())
            .collect::<Vec<_>>(),
        [Some("FLAG"), Some("GUARDED"), Some("RETURNED")]
    );
    assert!(
        doc.reads
            .iter()
            .all(|read| read.function.as_deref() == Some("api"))
    );
    assert_eq!(doc.reads[1].guard.as_ref().unwrap().condition_key, "FLAG");
    assert_eq!(doc.coverage_gaps.len(), 1);
}

#[test]
fn python_simple_if_uses_the_prior_read_and_keeps_both_guard_directions() {
    let path = RelativePath::new("app.py").unwrap();
    let input = concat!(
        "import os\n",
        "enabled = os.getenv('CACHE', 'false')\n",
        "if enabled:\n",
        "    redis_url = os.environ['REDIS_URL']\n",
        "else:\n",
        "    mode = os.getenv('FALLBACK')\n",
        "last = os.getenv('UNCONDITIONAL')\n",
    );
    let out = parse_python_env(input, &path, 4096).unwrap();
    assert_eq!(out.reads.len(), 4);
    assert_eq!(out.reads[1].guard.as_ref().unwrap().condition_key, "CACHE");
    assert!(out.reads[1].guard.as_ref().unwrap().truthy);
    assert!(!out.reads[2].guard.as_ref().unwrap().truthy);
    assert_eq!(
        out.reads[1].guard.as_ref().unwrap().condition_source,
        out.reads[0].source
    );
    assert!(out.reads[3].guard.is_none());
}

#[test]
fn python_direct_imports_defaults_and_casts_are_parsed_without_execution() {
    let path = RelativePath::new("src/app.py").unwrap();
    let input = concat!(
        "import os as operating\n",
        "from os import environ as env, getenv as read\n",
        "port = int(operating.getenv('PORT', '8080'))\n",
        "required = env['REQUIRED']\n",
        "flag = bool(read('FLAG', 'false'))\n",
        "nullable = operating.environ.get('NULLABLE')\n",
        "dynamic = read(var_name)\n",
        "token = read('API_TOKEN', 'synthetic-python-canary')\n",
        "raise RuntimeError('this file must never execute')\n",
    );
    let result = parse_python_env(input, &path, 4096).unwrap();
    assert_eq!(result.reads.len(), 6);
    let port = &result.reads[0];
    assert_eq!(port.key.as_deref(), Some("PORT"));
    assert_eq!(port.cast, Some(PythonCast::Int));
    assert_eq!(
        port.default,
        ConfigValue::Known {
            value: Scalar::String("8080".into())
        }
    );
    assert_eq!(port.source.line_column(), (3, 12));
    assert_eq!(result.reads[1].kind, PythonReadKind::EnvironSubscript);
    assert_eq!(result.reads[1].default, ConfigValue::Missing {});
    assert_eq!(result.reads[2].cast, Some(PythonCast::Bool));
    assert_eq!(
        result.reads[2].default,
        ConfigValue::Known {
            value: Scalar::String("false".into())
        }
    );
    assert_eq!(result.reads[3].default, ConfigValue::Null {});
    assert_eq!(result.reads[4].key, None);
    assert_eq!(
        result.reads[4].default,
        ConfigValue::Unknown {
            reason: UnknownReason::Unsupported
        }
    );
    assert_eq!(result.reads[5].default, ConfigValue::Redacted {});
    assert!(!format!("{result:?}").contains("synthetic-python-canary"));
}

#[test]
fn python_ignores_text_and_comment_matches_and_never_claims_shadowed_bindings() {
    let path = RelativePath::new("app.py").unwrap();
    let input = concat!(
        "import os as o\n",
        "# o.getenv('COMMENT')\n",
        "message = \"o.getenv('STRING')\"\n",
        "before = o.getenv('BEFORE')\n",
        "o = fake\n",
        "after = o.getenv('AFTER')\n",
        "from os import getenv as o\n",
        "again = o('AGAIN')\n",
        "def function(o):\n",
        "    return o('PARAMETER')\n",
    );
    let result = parse_python_env(input, &path, 4096).unwrap();
    assert_eq!(
        result
            .reads
            .iter()
            .map(|read| read.key.as_deref())
            .collect::<Vec<_>>(),
        [Some("BEFORE"), Some("AGAIN")]
    );
    assert_eq!(result.coverage_gaps.len(), 1);
    assert!(parse_python_env(input, &path, 6).is_err());
    assert!(parse_python_env("import os\nos.getenv(", &path, 4096).is_err());
}
