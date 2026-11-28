use configwitness_core::{
    RelativePath, StructuralFormat, parse_compose_dotenv, parse_compose_yaml, parse_dockerfile_env,
    parse_python_env, parse_structure,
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
        for format in [
            StructuralFormat::Json,
            StructuralFormat::Yaml,
            StructuralFormat::Toml,
        ] {
            let _ = parse_structure(format, &input, &path, 4096);
        }
    }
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
