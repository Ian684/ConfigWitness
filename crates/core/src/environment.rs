use crate::{
    ConfigValue, KeyId, RelativePath, Scalar, ScopeKind, SourceSpan, StructuralFormat,
    StructuralPath, dotenv::looks_sensitive, parse_structure, rules::validate_key,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema_version: Version,
    bindings: Vec<Binding>,
    #[serde(default)]
    processes: Vec<Process>,
}

#[derive(Deserialize)]
enum Version {
    #[serde(
        rename = "confsequence-environment/1",
        alias = "configwitness-environment/1"
    )]
    V1,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    key: KeyId,
    value: ConfigValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Process {
    path: RelativePath,
    service: String,
}

pub(crate) struct Metadata {
    pub(crate) bindings: Vec<(KeyId, ConfigValue, SourceSpan)>,
    pub(crate) processes: BTreeMap<RelativePath, (String, SourceSpan)>,
}

pub(crate) fn parse_metadata(
    text: &str,
    path: &RelativePath,
    scenario_id: &str,
    image: bool,
    max_bytes: usize,
) -> Result<Metadata, ()> {
    let structure =
        parse_structure(StructuralFormat::Json, text, path, max_bytes).map_err(|_| ())?;
    let input: Input = serde_json::from_str(text).map_err(|_| ())?;
    let Version::V1 = input.schema_version;
    if input.bindings.len() > 4096
        || input.processes.len() > 256
        || (image && !input.processes.is_empty())
    {
        return Err(());
    }
    let mut spans = BTreeMap::new();
    let mut process_spans = BTreeMap::new();
    for node in structure.nodes {
        match node.path.as_slice() {
            [
                StructuralPath::Key(collection),
                StructuralPath::Index(index),
                StructuralPath::Key(field),
            ] if collection == "bindings" && field == "value" => {
                spans.insert(*index, node.source.ok_or(())?);
            }
            [
                StructuralPath::Key(collection),
                StructuralPath::Index(index),
            ] if collection == "processes" => {
                process_spans.insert(*index, node.source.ok_or(())?);
            }
            _ => {}
        }
    }
    let mut keys = BTreeSet::new();
    let mut result = Vec::new();
    for (index, Binding { key, mut value }) in input.bindings.into_iter().enumerate() {
        validate_key(&key).map_err(|_| ())?;
        let scope_allowed = match key.scope {
            ScopeKind::ContainerRuntime => image,
            ScopeKind::HostInterpolation => !image && key.owner == scenario_id,
            ScopeKind::Process => !image && RelativePath::new(&key.owner).is_ok(),
            _ => false,
        };
        if !scope_allowed
            || !keys.insert(key.clone())
            || !matches!(
                value,
                ConfigValue::Known {
                    value: Scalar::String(_)
                } | ConfigValue::Missing {}
                    | ConfigValue::Redacted {}
            )
        {
            return Err(());
        }
        if looks_sensitive(&key.name) && !matches!(value, ConfigValue::Missing {}) {
            value = ConfigValue::Redacted {};
        }
        result.push((key, value, spans.get(&index).ok_or(())?.clone()));
    }
    let mut processes = BTreeMap::new();
    for (index, process) in input.processes.into_iter().enumerate() {
        if process.service.is_empty()
            || process.service.len() > 96
            || !process
                .service
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            || processes
                .insert(
                    process.path,
                    (
                        process.service,
                        process_spans.get(&index).ok_or(())?.clone(),
                    ),
                )
                .is_some()
        {
            return Err(());
        }
    }
    Ok(Metadata {
        bindings: result,
        processes,
    })
}
