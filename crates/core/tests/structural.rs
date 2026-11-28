use configwitness_core::{
    RelativePath, StructuralError, StructuralFormat as F, StructuralKind as K, StructuralPath as P,
    parse_structure,
};

#[test]
fn structured_formats_share_paths_without_sharing_scalar_values() {
    let fixtures = [
        (
            F::Json,
            "config.json",
            "{\n  \"é\": [true, \"marker-private\"], \"a.b\": null\n}",
            K::Null,
        ),
        (
            F::Yaml,
            "config.yaml",
            "é: [true, marker-private]\n'a.b': null\n",
            K::Null,
        ),
        (
            F::Toml,
            "config.toml",
            "é = [true, 'marker-private']\n'a.b' = 3\n",
            K::Number,
        ),
    ];
    for (format, filename, input, last) in fixtures {
        let needs_quoted_key = format == F::Toml;
        let document = if needs_quoted_key {
            input.replace("é =", "'é' =")
        } else {
            input.to_owned()
        };
        let parsed = parse_structure(
            format,
            &document,
            &RelativePath::new(filename).unwrap(),
            4096,
        )
        .unwrap();
        let get = |path: &[P]| parsed.nodes.iter().find(|node| node.path == path).unwrap();
        assert_eq!(get(&[]).kind, K::Mapping);
        assert_eq!(get(&[P::Key("é".into()), P::Index(0)]).kind, K::Boolean);
        let child = get(&[P::Key("é".into()), P::Index(1)]);
        let span = child.source.as_ref().unwrap().bytes();
        assert!(document[span.start as usize..span.end as usize].contains("marker-private"));
        assert_eq!(child.kind, K::String);
        assert_eq!(get(&[P::Key("a.b".into())]).kind, last);
        assert!(
            !serde_json::to_string(&parsed)
                .unwrap()
                .contains("marker-private")
        );
    }
}

#[test]
fn structural_parsers_reject_ambiguity_and_bound_nesting() {
    let path = RelativePath::new("input").unwrap();
    for (format, document) in [
        (F::Json, r#"{"a":1,"\u0061":2}"#),
        (F::Yaml, "a: &anchor [1]\nb: *anchor\n"),
        (F::Yaml, "a: 1\na: 2\n"),
        (F::Toml, "a=1\na=2\n"),
    ] {
        assert!(parse_structure(format, document, &path, 4096).is_err());
    }
    let nested = format!("{}0{}", "[".repeat(40), "]".repeat(40));
    assert!(matches!(
        parse_structure(F::Json, &nested, &path, 4096),
        Err(StructuralError::Limit)
    ));
    assert!(matches!(
        parse_structure(F::Json, "[1,2]", &path, 2),
        Err(StructuralError::Limit)
    ));
}
