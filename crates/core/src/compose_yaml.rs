use crate::compose::{ReferenceRole, interpolate_with_lookup};
use crate::dotenv::{
    DotenvBinding, DotenvDocument, DotenvInput, ParsedDotenv, looks_sensitive,
    parse_compose_dotenv_lookup,
};
use crate::{
    ComposeInterpolationError, ConfigValue, DockerEnv, RelativePath, Scalar, SourceSpan,
    UnknownReason,
};
use saphyr_parser::{Event, Parser, ScalarStyle, ScanError, Span};
use serde::Serialize;
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    iter::Peekable,
    net::{IpAddr, Ipv4Addr},
};

#[derive(Debug, Eq, PartialEq)]
pub enum ComposeYamlError {
    Limit,
    Malformed,
    Unsupported,
    DuplicateKey,
    Interpolation(ComposeInterpolationError),
    RequiredHostInput { name: String, source: SourceSpan },
    EnvFileUnavailable(RelativePath),
    EnvFileInvalid(SourceSpan),
}

enum FieldError {
    Unavailable,
    Compose(ComposeYamlError),
}

impl From<ComposeYamlError> for FieldError {
    fn from(error: ComposeYamlError) -> Self {
        Self::Compose(error)
    }
}

const UNDISCLOSED_HOST: ConfigValue = ConfigValue::Unknown {
    reason: UnknownReason::Unavailable,
};

#[derive(Debug, Serialize)]
pub struct ComposeDocument {
    pub services: BTreeMap<String, ComposeService>,
}

#[derive(Debug, Default, Serialize)]
pub struct ComposeService {
    pub environment: BTreeMap<String, ComposeBinding>,
    pub ports: Vec<ComposePort>,
    pub env_files: Vec<ComposeEnvFile>,
    pub profiles: BTreeSet<String>,
    #[serde(skip)]
    pub(crate) profile_inputs: Vec<(String, SourceSpan)>,
    pub coverage_gaps: Vec<&'static str>,
}

impl ComposeService {
    /// Profile activation for a project-wide operation without explicit service targets.
    pub fn enabled_by_profiles(&self, active: &BTreeSet<String>) -> bool {
        self.profiles.is_empty() || active.contains("*") || !self.profiles.is_disjoint(active)
    }

    /// Resolve supplied dotenv inputs. A map entry with no content records a known absent file.
    /// Paths are anchored to the caller's Compose project directory.
    pub fn resolve_environment(
        &self,
        base: Option<&RelativePath>,
        files: &BTreeMap<RelativePath, Option<&str>>,
        host: &BTreeMap<String, ConfigValue>,
        sensitive: &BTreeSet<String>,
        max_bytes: usize,
    ) -> Result<BTreeMap<String, ComposeBinding>, ComposeYamlError> {
        let limit = max_bytes.min(1024 * 1024);
        let mut input_left = limit;
        let mut output_left = limit;
        let mut provenance_left = 65536usize;
        let mut merged = BTreeMap::<String, ComposeBinding>::new();
        let redacted = ConfigValue::Redacted {};
        let private = |name: &str| sensitive.contains(name) || looks_sensitive(name);
        let present =
            |value: &&ConfigValue| !matches!(value, ConfigValue::Missing {} | ConfigValue::Null {});
        // An unresolved file may change the final values supplied by any env file.
        for declaration in self
            .env_files
            .iter()
            .filter(|_| !self.coverage_gaps.contains(&"env_file"))
        {
            let path = match base {
                Some(base) => RelativePath::new(format!("{base}/{}", declaration.path))
                    .map_err(|_| ComposeYamlError::Unsupported)?,
                None => declaration.path.clone(),
            };
            let input = match files.get(&path) {
                Some(Some(input)) => *input,
                Some(None) if !declaration.required => continue,
                _ => return Err(ComposeYamlError::EnvFileUnavailable(path)),
            };
            input_left = input_left
                .checked_sub(input.len())
                .ok_or(ComposeYamlError::Limit)?;
            let parse_budget = input.len().max(output_left).min(limit);
            let (doc, required_input, inputs) = {
                let inherited = |name: &str| {
                    host.get(name)
                        .filter(present)
                        .or_else(|| self.environment.get(name).map(|binding| &binding.value))
                        .filter(present)
                        .map(|value| if private(name) { &redacted } else { value })
                };
                let earlier = |key: &str| merged.get(key).map(|binding| &binding.value);
                if declaration.raw {
                    parse_raw_env(input, &path, &inherited, &private, output_left)?
                } else {
                    parse_compose_dotenv_lookup(
                        input,
                        &path,
                        &inherited,
                        &earlier,
                        sensitive,
                        parse_budget,
                    )
                    .map_err(|_| ComposeYamlError::Limit)?
                }
            };
            if let Some((name, source)) = required_input {
                return Err(ComposeYamlError::RequiredHostInput { name, source });
            }
            if let Some(issue) = doc.issues.into_iter().next() {
                return Err(ComposeYamlError::EnvFileInvalid(issue));
            }
            let mut local_sources = Vec::<BTreeSet<String>>::new();
            for (binding, inputs) in doc.bindings.into_iter().zip(inputs) {
                let mut sources = BTreeSet::new();
                for input in inputs {
                    provenance_left = provenance_left
                        .checked_sub(1)
                        .ok_or(ComposeYamlError::Limit)?;
                    let inherited = match &input {
                        DotenvInput::Inherited(name)
                            if host.get(name).filter(present).is_some() =>
                        {
                            sources.insert(name.clone());
                            continue;
                        }
                        DotenvInput::Inherited(name) => {
                            self.environment.get(name).map(|b| &b.host_references)
                        }
                        DotenvInput::Previous(index) => local_sources.get(*index),
                        DotenvInput::Earlier(name) => merged.get(name).map(|b| &b.host_references),
                    };
                    if let Some(inherited) = inherited {
                        provenance_left = provenance_left
                            .checked_sub(inherited.len())
                            .ok_or(ComposeYamlError::Limit)?;
                        sources.extend(inherited.iter().cloned());
                    }
                }
                local_sources.push(sources.clone());
                match &binding.value {
                    ConfigValue::Missing {} => continue,
                    ConfigValue::Unknown {
                        reason: UnknownReason::Limit,
                    } => return Err(ComposeYamlError::Limit),
                    ConfigValue::Known {
                        value: Scalar::String(text),
                    } => {
                        output_left = output_left
                            .checked_sub(text.len())
                            .ok_or(ComposeYamlError::Limit)?;
                    }
                    _ => {}
                }
                merge_binding(
                    &mut merged,
                    binding.key,
                    ComposeBinding {
                        value: binding.value,
                        source: binding.source,
                        shadowed: Vec::new(),
                        host_references: sources,
                        host_guards: BTreeSet::new(),
                        validation_inputs: Vec::new(),
                    },
                );
            }
        }
        for (key, binding) in &self.environment {
            let mut binding = binding.clone();
            if private(key) {
                binding.value = ConfigValue::Redacted {};
            }
            merge_binding(&mut merged, key.clone(), binding);
        }
        Ok(merged)
    }
}

fn parse_raw_env<'a>(
    input: &str,
    path: &RelativePath,
    inherited: &impl Fn(&str) -> Option<&'a ConfigValue>,
    private: &impl Fn(&str) -> bool,
    mut remaining: usize,
) -> Result<ParsedDotenv, ComposeYamlError> {
    let mut result = DotenvDocument::default();
    let mut inputs = Vec::new();
    let mut offset = 0;
    for (line_index, raw) in input.split_inclusive('\n').enumerate() {
        if raw.len() > 65536 || (raw.len() == 65536 && !raw.ends_with('\n')) {
            return Err(ComposeYamlError::Limit);
        }
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let start = offset;
        offset += raw.len();
        let content = if line_index == 0 {
            line.strip_prefix('\u{feff}').unwrap_or(line)
        } else {
            line
        };
        let text = content.trim_start_matches(char::is_whitespace);
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let prefix = &content[..content.len() - text.len()];
        let source = SourceSpan::new(
            path.as_str(),
            (start + line.len() - text.len()) as u64,
            (start + line.len()) as u64,
            line_index as u32 + 1,
            prefix.chars().count() as u32 + 1,
        )
        .map_err(|_| ComposeYamlError::Malformed)?;
        let (key, literal) = text
            .split_once('=')
            .map_or((text, None), |(key, value)| (key, Some(value)));
        if key.is_empty()
            || key.contains([' ', '\t', '\0'])
            || literal.is_some_and(|value| value.contains('\0'))
        {
            return Err(ComposeYamlError::EnvFileInvalid(source));
        }
        let inherited = inherited(key);
        let text = literal.or(match inherited {
            Some(ConfigValue::Known {
                value: Scalar::String(text),
            }) => Some(text.as_str()),
            _ => None,
        });
        let value = match (text, inherited) {
            (Some(text), _) => {
                if private(key) {
                    ConfigValue::Redacted {}
                } else {
                    remaining = remaining
                        .checked_sub(text.len())
                        .ok_or(ComposeYamlError::Limit)?;
                    ConfigValue::Known {
                        value: Scalar::String(text.to_owned()),
                    }
                }
            }
            (None, Some(value)) => value.clone(),
            (None, None) => continue,
        };
        result.bindings.push(DotenvBinding {
            key: key.to_owned(),
            value,
            source,
        });
        inputs.push(if literal.is_none() {
            BTreeSet::from([DotenvInput::Inherited(key.to_owned())])
        } else {
            BTreeSet::new()
        });
    }
    Ok((result, None, inputs))
}

#[derive(Clone, Debug, Serialize)]
pub struct ComposeBinding {
    pub value: ConfigValue,
    pub source: SourceSpan,
    pub shadowed: Vec<SourceSpan>,
    pub host_references: BTreeSet<String>,
    /// Host variables consulted only by fallback or alternative operators.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub host_guards: BTreeSet<String>,
    /// Required inputs and their spans, including validation before an override.
    #[serde(skip)]
    pub validation_inputs: Vec<(String, SourceSpan)>,
}

#[derive(Debug, Serialize)]
pub struct ContainerEnvironment {
    pub bindings: BTreeMap<String, ComposeBinding>,
    pub image_environment_complete: bool,
}

impl ContainerEnvironment {
    pub fn value(&self, name: &str) -> &ConfigValue {
        if let Some(binding) = self.bindings.get(name) {
            &binding.value
        } else if self.image_environment_complete
            && !matches!(name, "PATH" | "HOME" | "HOSTNAME" | "TERM")
        {
            &ConfigValue::Missing {}
        } else {
            &ConfigValue::Unknown {
                reason: UnknownReason::Unavailable,
            }
        }
    }
}

/// Compose service declarations mask image defaults. Run inputs already reflect
/// the selected project's host lookup; unresolved bare run inputs have no effect.
pub fn resolve_container_environment(
    image: Option<&DockerEnv>,
    service: &BTreeMap<String, ComposeBinding>,
    run: &BTreeMap<String, ComposeBinding>,
    sensitive: &BTreeSet<String>,
) -> ContainerEnvironment {
    let mut bindings = BTreeMap::new();
    if let Some(image) = image {
        bindings.extend(image.environment.iter().map(|(key, value)| {
            (
                key.clone(),
                ComposeBinding {
                    value: value.value.clone(),
                    source: value.source.clone(),
                    shadowed: Vec::new(),
                    host_references: BTreeSet::new(),
                    host_guards: BTreeSet::new(),
                    validation_inputs: Vec::new(),
                },
            )
        }));
    }
    for (key, binding) in service {
        let mut binding = binding.clone();
        if matches!(binding.value, ConfigValue::Null {}) {
            binding.value = ConfigValue::Missing {};
        }
        merge_binding(&mut bindings, key.clone(), binding);
    }
    for (key, binding) in run {
        if !matches!(
            binding.value,
            ConfigValue::Missing {} | ConfigValue::Null {}
        ) {
            merge_binding(&mut bindings, key.clone(), binding.clone());
        }
    }
    for (key, binding) in &mut bindings {
        if (sensitive.contains(key) || looks_sensitive(key))
            && !matches!(
                binding.value,
                ConfigValue::Missing {} | ConfigValue::Null {}
            )
        {
            binding.value = ConfigValue::Redacted {};
        }
    }
    ContainerEnvironment {
        bindings,
        image_environment_complete: image.is_some_and(|image| image.base_environment_complete),
    }
}

#[derive(Debug, Serialize)]
pub struct ComposePort {
    pub published: Option<u16>,
    pub published_end: Option<u16>,
    pub target: u16,
    pub host_ip: Option<IpAddr>,
    pub protocol: String,
    pub mode: Option<String>,
    pub name: Option<String>,
    pub app_protocol: Option<String>,
    pub source: SourceSpan,
    #[serde(skip)]
    pub(crate) host_inputs: BTreeMap<String, ReferenceRole>,
}

impl ComposePort {
    fn identity(&self) -> (IpAddr, u16, Option<u16>, Option<u16>, String) {
        (
            self.host_ip.unwrap_or(Ipv4Addr::UNSPECIFIED.into()),
            self.target,
            self.published,
            self.published_end,
            self.protocol.clone(),
        )
    }
}

#[derive(Debug, Serialize)]
pub struct ComposeEnvFile {
    pub path: RelativePath,
    pub required: bool,
    pub raw: bool,
    pub source: SourceSpan,
}

/// Interpolate each document before merging supported fields.
pub fn parse_compose_files(
    files: &[(&RelativePath, &str)],
    host: &BTreeMap<String, ConfigValue>,
    max_bytes: usize,
) -> Result<ComposeDocument, ComposeYamlError> {
    parse_compose_files_with_host_policy(files, host, false, max_bytes)
}

pub(crate) fn parse_compose_files_with_host_policy(
    files: &[(&RelativePath, &str)],
    host: &BTreeMap<String, ConfigValue>,
    partial_host: bool,
    max_bytes: usize,
) -> Result<ComposeDocument, ComposeYamlError> {
    let limit = max_bytes.min(1024 * 1024);
    if files.is_empty() || files.len() > 32 {
        return Err(ComposeYamlError::Limit);
    }
    let mut input_remaining = limit;
    let mut output_remaining = limit;
    let mut services = BTreeMap::<String, ComposeService>::new();
    for &(path, input) in files {
        input_remaining = input_remaining
            .checked_sub(input.len())
            .ok_or(ComposeYamlError::Limit)?;
        let layer = lower_compose(read_yaml(input)?, input, path, host, partial_host, limit)?;
        for (name, declarations) in layer.services {
            let aggregate = services.entry(name).or_default();
            for (key, next) in declarations.environment {
                if let ConfigValue::Known {
                    value: Scalar::String(text),
                } = &next.value
                {
                    output_remaining = output_remaining
                        .checked_sub(text.len())
                        .ok_or(ComposeYamlError::Limit)?;
                }
                merge_binding(&mut aggregate.environment, key, next);
            }
            let mut port_index: BTreeMap<_, _> = aggregate
                .ports
                .iter()
                .enumerate()
                .map(|(index, port)| (port.identity(), index))
                .collect();
            for port in declarations.ports {
                let index = port_index
                    .entry(port.identity())
                    .or_insert(aggregate.ports.len());
                if *index == aggregate.ports.len() {
                    aggregate.ports.push(port);
                } else {
                    aggregate.ports[*index] = port;
                }
            }
            merge_env_files(&mut aggregate.env_files, declarations.env_files);
            aggregate.profiles.extend(declarations.profiles);
            aggregate.profile_inputs.extend(declarations.profile_inputs);
            for gap in declarations.coverage_gaps {
                if !aggregate.coverage_gaps.contains(&gap) {
                    aggregate.coverage_gaps.push(gap);
                }
            }
        }
    }
    Ok(ComposeDocument { services })
}

fn merge_binding(
    bindings: &mut BTreeMap<String, ComposeBinding>,
    key: String,
    mut next: ComposeBinding,
) {
    if let Some(old) = bindings.remove(&key) {
        let mut history = old.shadowed;
        history.push(old.source);
        history.append(&mut next.shadowed);
        next.shadowed = history;
        let mut validations = old.validation_inputs;
        validations.append(&mut next.validation_inputs);
        next.validation_inputs = validations;
    }
    bindings.insert(key, next);
}

fn merge_env_files(files: &mut Vec<ComposeEnvFile>, next: Vec<ComposeEnvFile>) {
    let mut positions: BTreeMap<_, _> = files
        .iter()
        .enumerate()
        .map(|(index, file)| (file.path.clone(), index))
        .collect();
    for file in next {
        let index = positions.entry(file.path.clone()).or_insert(files.len());
        if *index == files.len() {
            files.push(file);
        } else {
            files[*index] = file;
        }
    }
}

#[derive(Clone)]
pub(crate) struct Node<'a> {
    pub(crate) value: Yaml<'a>,
    pub(crate) span: Span,
}

#[derive(Clone)]
pub(crate) enum Yaml<'a> {
    Map(BTreeMap<Cow<'a, str>, Node<'a>>),
    List(Vec<Node<'a>>),
    Scalar(Cow<'a, str>, ScalarStyle),
}

/// Observe service declarations in one Compose document.
/// The caller supplies an explicit host interpolation map. No files are opened.
pub fn parse_compose_yaml(
    input: &str,
    path: &RelativePath,
    host: &BTreeMap<String, ConfigValue>,
    max_bytes: usize,
) -> Result<ComposeDocument, ComposeYamlError> {
    let limit = max_bytes.min(1024 * 1024);
    if input.len() > limit {
        return Err(ComposeYamlError::Limit);
    }
    let root = read_yaml(input)?;
    lower_compose(root, input, path, host, false, limit)
}

/// Reads a Compose document: anchors, aliases and merge keys are expanded.
pub(crate) fn read_yaml(input: &str) -> Result<Node<'_>, ComposeYamlError> {
    read_yaml_with(input, true)
}

/// Reads a YAML document for structural spans. Aliases are rejected there:
/// an expanded alias would report the span of its anchor.
pub(crate) fn read_yaml_without_aliases(input: &str) -> Result<Node<'_>, ComposeYamlError> {
    read_yaml_with(input, false)
}

fn read_yaml_with(input: &str, aliases: bool) -> Result<Node<'_>, ComposeYamlError> {
    let mut stream = Parser::new_from_iter(input.chars()).peekable();
    if !matches!(stream.next(), Some(Ok((Event::StreamStart, _))))
        || !matches!(stream.next(), Some(Ok((Event::DocumentStart(_), _))))
    {
        return Err(ComposeYamlError::Malformed);
    }
    let mut anchors = Anchors {
        nodes: HashMap::new(),
        budget: ALIAS_NODE_BUDGET,
        enabled: aliases,
    };
    let root = parse_node(&mut stream, 0, &mut anchors)?;
    if !matches!(stream.next(), Some(Ok((Event::DocumentEnd, _))))
        || !matches!(stream.next(), Some(Ok((Event::StreamEnd, _))))
    {
        return Err(ComposeYamlError::Unsupported);
    }
    Ok(root)
}

fn lower_compose(
    root: Node<'_>,
    input: &str,
    path: &RelativePath,
    host: &BTreeMap<String, ConfigValue>,
    partial_host: bool,
    limit: usize,
) -> Result<ComposeDocument, ComposeYamlError> {
    let positions: Vec<_> = input
        .char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(input.len()))
        .collect();
    let ctx = Lower {
        path,
        host,
        partial_host,
        positions,
        limit,
    };
    let root = root.map()?;
    if root.contains_key("include") {
        return Err(ComposeYamlError::Unsupported);
    }
    let services = root
        .get("services")
        .ok_or(ComposeYamlError::Unsupported)?
        .map()?;
    let mut result = BTreeMap::new();
    let mut remaining = limit;
    for (name, node) in services {
        let service = node.map()?;
        if service.contains_key("extends") {
            return Err(ComposeYamlError::Unsupported);
        }
        let mut lowered = ComposeService::default();
        if let Some(environment) = service.get("environment") {
            lowered.environment = ctx.environment(environment, &mut remaining)?;
        }
        if let Some(ports) = service.get("ports") {
            ctx.ports(ports, &mut lowered)?;
        }
        if let Some(env_files) = service.get("env_file") {
            ctx.env_files(env_files, &mut lowered)?;
        }
        if let Some(profiles) = service.get("profiles") {
            ctx.profiles(profiles, &mut lowered)?;
        }
        for gap in ["build", "configs", "secrets"] {
            if service.contains_key(gap) {
                lowered.coverage_gaps.push(gap);
            }
        }
        result.insert(name.to_string(), lowered);
    }
    Ok(ComposeDocument { services: result })
}

/// Nodes that aliases may copy in one document. Aliases share structure in
/// YAML but are expanded here, so a small file could otherwise expand
/// exponentially ("billion laughs").
const ALIAS_NODE_BUDGET: usize = 100_000;

struct Anchors<'a> {
    nodes: HashMap<usize, Node<'a>>,
    budget: usize,
    /// When false, any anchor, alias or merge key is Unsupported.
    enabled: bool,
}

fn node_count(node: &Node<'_>) -> usize {
    match &node.value {
        Yaml::Scalar(..) => 1,
        Yaml::List(items) => 1 + items.iter().map(node_count).sum::<usize>(),
        Yaml::Map(map) => 1 + map.values().map(node_count).sum::<usize>(),
    }
}

/// Reads one node. Anchors (`&a`), aliases (`*a`) and merge keys (`<<: *a`,
/// `<<: [*a, *b]`) follow YAML 1.1 as Compose applies them: keys written in
/// the mapping win over merged ones, and an earlier merged mapping wins over a
/// later one. Tags stay unsupported.
fn parse_node<'a>(
    stream: &mut Peekable<impl Iterator<Item = Result<(Event<'a>, Span), ScanError>>>,
    depth: usize,
    anchors: &mut Anchors<'a>,
) -> Result<Node<'a>, ComposeYamlError> {
    if depth >= 32 {
        return Err(ComposeYamlError::Limit);
    }
    let (event, start) = stream
        .next()
        .ok_or(ComposeYamlError::Malformed)?
        .map_err(|_| ComposeYamlError::Malformed)?;
    let (value, span, anchor) = match event {
        Event::Alias(_) if !anchors.enabled => return Err(ComposeYamlError::Unsupported),
        Event::Alias(id) => {
            let node = anchors
                .nodes
                .get(&id)
                .cloned()
                .ok_or(ComposeYamlError::Malformed)?;
            anchors.budget = anchors
                .budget
                .checked_sub(node_count(&node))
                .ok_or(ComposeYamlError::Limit)?;
            return Ok(node);
        }
        Event::Scalar(data, style, anchor, None) => (Yaml::Scalar(data, style), start, anchor),
        Event::SequenceStart(anchor, None) => {
            let mut list = Vec::new();
            while !matches!(stream.peek(), Some(Ok((Event::SequenceEnd, _)))) {
                list.push(parse_node(stream, depth + 1, anchors)?);
            }
            (Yaml::List(list), closing(stream, start)?, anchor)
        }
        Event::MappingStart(anchor, None) => {
            let mut map = BTreeMap::new();
            let mut merged = Vec::new();
            while !matches!(stream.peek(), Some(Ok((Event::MappingEnd, _)))) {
                let key = parse_node(stream, depth + 1, anchors)?;
                let Yaml::Scalar(name, _) = key.value else {
                    return Err(ComposeYamlError::Unsupported);
                };
                if name.is_empty() || name.chars().any(char::is_control) {
                    return Err(ComposeYamlError::Unsupported);
                }
                let node = parse_node(stream, depth + 1, anchors)?;
                if name.as_ref() == "<<" && !anchors.enabled {
                    return Err(ComposeYamlError::Unsupported);
                }
                if name.as_ref() == "<<" {
                    match node.value {
                        Yaml::Map(m) => merged.push(m),
                        Yaml::List(items) => {
                            for item in items {
                                match item.value {
                                    Yaml::Map(m) => merged.push(m),
                                    _ => return Err(ComposeYamlError::Unsupported),
                                }
                            }
                        }
                        Yaml::Scalar(..) => return Err(ComposeYamlError::Unsupported),
                    }
                    continue;
                }
                if map.insert(name, node).is_some() {
                    return Err(ComposeYamlError::DuplicateKey);
                }
            }
            for m in merged {
                for (k, v) in m {
                    map.entry(k).or_insert(v);
                }
            }
            (Yaml::Map(map), closing(stream, start)?, anchor)
        }
        _ => return Err(ComposeYamlError::Unsupported),
    };
    let node = Node { value, span };
    if anchor != 0 && !anchors.enabled {
        return Err(ComposeYamlError::Unsupported);
    }
    if anchor != 0 {
        anchors.budget = anchors
            .budget
            .checked_sub(node_count(&node))
            .ok_or(ComposeYamlError::Limit)?;
        anchors.nodes.insert(anchor, node.clone());
    }
    Ok(node)
}

fn closing<'a>(
    stream: &mut impl Iterator<Item = Result<(Event<'a>, Span), ScanError>>,
    start: Span,
) -> Result<Span, ComposeYamlError> {
    let (_, end) = stream
        .next()
        .ok_or(ComposeYamlError::Malformed)?
        .map_err(|_| ComposeYamlError::Malformed)?;
    Ok(Span::new(start.start, end.end))
}

impl<'a> Node<'a> {
    fn map(&self) -> Result<&BTreeMap<Cow<'a, str>, Self>, ComposeYamlError> {
        match &self.value {
            Yaml::Map(value) => Ok(value),
            _ => Err(ComposeYamlError::Unsupported),
        }
    }

    fn text(&self) -> Result<Option<&str>, ComposeYamlError> {
        let Yaml::Scalar(text, style) = &self.value else {
            return Err(ComposeYamlError::Unsupported);
        };
        if *style == ScalarStyle::Plain {
            if text.is_empty() || text == "~" || text.eq_ignore_ascii_case("null") {
                return Ok(None);
            }
            if ["true", "false"]
                .iter()
                .any(|boolean| text.eq_ignore_ascii_case(boolean))
            {
                return Err(ComposeYamlError::Unsupported);
            }
            if text.parse::<f64>().is_ok()
                && text
                    .parse::<i64>()
                    .ok()
                    .is_none_or(|number| number.to_string() != text.as_ref())
            {
                return Err(ComposeYamlError::Unsupported);
            }
        }
        Ok(Some(text))
    }
}

struct Lower<'a> {
    path: &'a RelativePath,
    host: &'a BTreeMap<String, ConfigValue>,
    partial_host: bool,
    positions: Vec<usize>,
    limit: usize,
}

impl Lower<'_> {
    fn host_value(&self, name: &str, role: ReferenceRole) -> Option<&ConfigValue> {
        // A required expression keeps its existing project-level diagnostic.
        self.host
            .get(name)
            .or((self.partial_host && role != ReferenceRole::Required).then_some(&UNDISCLOSED_HOST))
    }

    fn source(&self, span: Span) -> Result<SourceSpan, ComposeYamlError> {
        let position = |index| {
            self.positions
                .get(index)
                .copied()
                .ok_or(ComposeYamlError::Malformed)
        };
        SourceSpan::new(
            self.path.as_str(),
            position(span.start.index())? as u64,
            position(span.end.index())? as u64,
            span.start.line() as u32,
            (span.start.col() + 1) as u32,
        )
        .map_err(|_| ComposeYamlError::Malformed)
    }

    fn environment(
        &self,
        node: &Node<'_>,
        remaining: &mut usize,
    ) -> Result<BTreeMap<String, ComposeBinding>, ComposeYamlError> {
        let mut bindings = BTreeMap::new();
        match &node.value {
            Yaml::Map(map) => {
                for (key, item) in map {
                    match item.text() {
                        Ok(text) => self.insert(&mut bindings, key, text, item.span, remaining)?,
                        // A plain boolean or non-integer number: Compose
                        // converts it to text with Go formatting, which is not
                        // modelled. Only this binding is Unknown, not the file.
                        Err(ComposeYamlError::Unsupported)
                            if matches!(item.value, Yaml::Scalar(_, ScalarStyle::Plain)) =>
                        {
                            self.insert_unknown(&mut bindings, key, item.span)?;
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            Yaml::List(items) => {
                for item in items {
                    let declaration = item.text()?.ok_or(ComposeYamlError::Unsupported)?;
                    let (key, value) = declaration
                        .split_once('=')
                        .map_or((declaration, None), |(key, value)| (key, Some(value)));
                    self.insert(&mut bindings, key, value, item.span, remaining)?;
                }
            }
            _ => return Err(ComposeYamlError::Unsupported),
        }
        Ok(bindings)
    }

    fn insert_unknown(
        &self,
        bindings: &mut BTreeMap<String, ComposeBinding>,
        name: &str,
        span: Span,
    ) -> Result<(), ComposeYamlError> {
        if !container_key(name) {
            return Err(ComposeYamlError::Unsupported);
        }
        let binding = ComposeBinding {
            value: ConfigValue::Unknown {
                reason: UnknownReason::Unsupported,
            },
            source: self.source(span)?,
            shadowed: Vec::new(),
            host_references: BTreeSet::new(),
            host_guards: BTreeSet::new(),
            validation_inputs: Vec::new(),
        };
        if bindings.insert(name.to_owned(), binding).is_some() {
            return Err(ComposeYamlError::DuplicateKey);
        }
        Ok(())
    }

    fn insert(
        &self,
        bindings: &mut BTreeMap<String, ComposeBinding>,
        name: &str,
        declaration: Option<&str>,
        span: Span,
        remaining: &mut usize,
    ) -> Result<(), ComposeYamlError> {
        if !container_key(name) {
            return Err(ComposeYamlError::Unsupported);
        }
        let references = RefCell::new(BTreeMap::new());
        let required = RefCell::new(BTreeSet::new());
        let lookup = |key: &str, role: ReferenceRole, contributes_value| {
            if contributes_value {
                references
                    .borrow_mut()
                    .entry(key.to_owned())
                    .and_modify(|current| *current = role.max(*current))
                    .or_insert(role);
            }
            if role == ReferenceRole::Required {
                required.borrow_mut().insert(key.to_owned());
            }
            self.host_value(key, role)
        };
        let interpolated = match declaration {
            Some(text) => interpolate_with_lookup(text, &lookup, *remaining)
                .map_err(|error| self.interpolation_error(error, span))?,
            // A bare entry is forwarded when available and omitted otherwise.
            None => lookup(name, ReferenceRole::Condition, true)
                .cloned()
                .unwrap_or(ConfigValue::Missing {}),
        };
        let value = if looks_sensitive(name)
            && !matches!(interpolated, ConfigValue::Missing {} | ConfigValue::Null {})
        {
            ConfigValue::Redacted {}
        } else {
            interpolated
        };
        if let ConfigValue::Known {
            value: Scalar::String(text),
        } = &value
        {
            *remaining = remaining
                .checked_sub(text.len())
                .ok_or(ComposeYamlError::Limit)?;
        }
        let references = references.into_inner();
        let source = self.source(span)?;
        let binding = ComposeBinding {
            value,
            source: source.clone(),
            shadowed: Vec::new(),
            host_references: references.keys().cloned().collect(),
            validation_inputs: required
                .into_inner()
                .into_iter()
                .map(|name| (name, source.clone()))
                .collect(),
            host_guards: references
                .into_iter()
                .filter_map(|(name, role)| (role == ReferenceRole::Condition).then_some(name))
                .collect(),
        };
        if bindings.insert(name.to_owned(), binding).is_some() {
            return Err(ComposeYamlError::DuplicateKey);
        }
        Ok(())
    }

    fn ports(&self, node: &Node<'_>, service: &mut ComposeService) -> Result<(), ComposeYamlError> {
        let Yaml::List(items) = &node.value else {
            return Err(ComposeYamlError::Unsupported);
        };
        let mut positions = BTreeMap::new();
        for port in Self::available_fields(items, service, "ports", |item| self.port(item))? {
            let index = positions
                .entry(port.identity())
                .or_insert(service.ports.len());
            if *index == service.ports.len() {
                service.ports.push(port);
            } else {
                service.ports[*index] = port;
            }
        }
        Ok(())
    }

    fn available_fields<T>(
        items: &[Node<'_>],
        service: &mut ComposeService,
        field: &'static str,
        parse: impl Fn(&Node<'_>) -> Result<T, FieldError>,
    ) -> Result<Vec<T>, ComposeYamlError> {
        let mut available = Vec::new();
        for item in items {
            match parse(item) {
                Ok(value) => available.push(value),
                Err(FieldError::Unavailable) => {
                    if !service.coverage_gaps.contains(&field) {
                        service.coverage_gaps.push(field);
                    }
                }
                Err(FieldError::Compose(error)) => return Err(error),
            }
        }
        Ok(available)
    }

    fn port(&self, item: &Node<'_>) -> Result<ComposePort, FieldError> {
        let source = self.source(item.span)?;
        let host_inputs = RefCell::new(BTreeMap::<String, ReferenceRole>::new());
        let record_input = |name: &str, role: ReferenceRole, contributes_value| {
            if contributes_value {
                host_inputs
                    .borrow_mut()
                    .entry(name.to_owned())
                    .and_modify(|previous| *previous = role.max(*previous))
                    .or_insert(role);
            }
        };
        if let Yaml::Map(map) = &item.value {
            if map.keys().any(|key| {
                !matches!(
                    key.as_ref(),
                    "target"
                        | "published"
                        | "host_ip"
                        | "protocol"
                        | "mode"
                        | "name"
                        | "app_protocol"
                )
            }) {
                return Err(ComposeYamlError::Unsupported.into());
            }
            let mut fields = BTreeMap::new();
            let mut unavailable = false;
            for (key, node) in map {
                match self.field_text_with_inputs(node, 256, &record_input) {
                    Ok(value) => {
                        fields.insert(key.as_ref(), value);
                    }
                    Err(FieldError::Unavailable) => unavailable = true,
                    Err(error) => return Err(error),
                }
            }
            if unavailable {
                return Err(FieldError::Unavailable);
            }
            let mut field = |key: &str| fields.remove(key);
            let target = field("target").ok_or(ComposeYamlError::Unsupported)?;
            let (published, published_end) = published_range(field("published").as_deref())?;
            let mode = field("mode");
            if mode
                .as_deref()
                .is_some_and(|mode| !matches!(mode, "ingress" | "host"))
            {
                return Err(ComposeYamlError::Unsupported.into());
            }
            return Ok(ComposePort {
                target: port_number(&target, false)?,
                published,
                published_end,
                host_ip: field("host_ip").as_deref().map(port_ip).transpose()?,
                protocol: port_protocol(field("protocol").as_deref().unwrap_or("tcp"))?,
                mode,
                name: field("name"),
                app_protocol: field("app_protocol"),
                source,
                host_inputs: host_inputs.into_inner(),
            });
        }
        let value = self.field_text_with_inputs(item, 256, &record_input)?;
        let (binding, protocol) = value.split_once('/').unwrap_or((&value, "tcp"));
        let (host, published, target) = match binding.rsplit_once(':') {
            Some((binding, target)) => match binding.rsplit_once(':') {
                Some((host, published)) => (Some(port_ip(host)?), Some(published), target),
                None => (None, Some(binding), target),
            },
            None => (None, None, binding),
        };
        let (published, published_end) =
            published_range(published.filter(|value| !value.is_empty()))?;
        if published_end.is_some() {
            return Err(ComposeYamlError::Unsupported.into());
        }
        Ok(ComposePort {
            target: port_number(target, false)?,
            published,
            published_end,
            host_ip: host,
            protocol: port_protocol(protocol)?,
            mode: Some("ingress".to_owned()),
            name: None,
            app_protocol: None,
            source,
            host_inputs: host_inputs.into_inner(),
        })
    }

    fn field_text(&self, node: &Node<'_>, max_bytes: usize) -> Result<String, FieldError> {
        self.field_text_with_inputs(node, max_bytes, &|_, _, _| {})
    }

    fn field_text_with_inputs(
        &self,
        node: &Node<'_>,
        max_bytes: usize,
        record_input: &impl Fn(&str, ReferenceRole, bool),
    ) -> Result<String, FieldError> {
        let text = node.text()?.ok_or(ComposeYamlError::Unsupported)?;
        match interpolate_with_lookup(
            text,
            &|name, role, contributes_value| {
                record_input(name, role, contributes_value);
                self.host_value(name, role)
            },
            self.limit.min(max_bytes),
        )
        .map_err(|error| self.interpolation_error(error, node.span))?
        {
            ConfigValue::Known {
                value: Scalar::String(value),
            } => Ok(value),
            ConfigValue::Unknown {
                reason: UnknownReason::Unavailable,
            }
            | ConfigValue::Redacted {}
                if self.partial_host =>
            {
                Err(FieldError::Unavailable)
            }
            _ => Err(ComposeYamlError::Unsupported.into()),
        }
    }

    fn interpolation_error(
        &self,
        error: ComposeInterpolationError,
        span: Span,
    ) -> ComposeYamlError {
        match error {
            ComposeInterpolationError::Required(name) => match self.source(span) {
                Ok(source) => ComposeYamlError::RequiredHostInput { name, source },
                Err(error) => error,
            },
            error => ComposeYamlError::Interpolation(error),
        }
    }

    fn env_files(
        &self,
        node: &Node<'_>,
        service: &mut ComposeService,
    ) -> Result<(), ComposeYamlError> {
        let items = match &node.value {
            Yaml::List(items) => items.as_slice(),
            Yaml::Scalar(..) => std::slice::from_ref(node),
            _ => return Err(ComposeYamlError::Unsupported),
        };
        let declarations = Self::available_fields(items, service, "env_file", |item| {
            let (path_node, required, raw) = if let Yaml::Map(map) = &item.value {
                if map
                    .keys()
                    .any(|key| !matches!(key.as_ref(), "path" | "required" | "format"))
                {
                    return Err(ComposeYamlError::Unsupported.into());
                }
                let required = match map.get("required").map(|node| &node.value) {
                    None => true,
                    Some(Yaml::Scalar(text, ScalarStyle::Plain))
                        if text.eq_ignore_ascii_case("true") =>
                    {
                        true
                    }
                    Some(Yaml::Scalar(text, ScalarStyle::Plain))
                        if text.eq_ignore_ascii_case("false") =>
                    {
                        false
                    }
                    _ => return Err(ComposeYamlError::Unsupported.into()),
                };
                let raw = match map.get("format").map(Node::text).transpose()? {
                    None => false,
                    Some(Some("raw")) => true,
                    _ => return Err(ComposeYamlError::Unsupported.into()),
                };
                (
                    map.get("path").ok_or(ComposeYamlError::Unsupported)?,
                    required,
                    raw,
                )
            } else {
                (item, true, false)
            };
            let text = self.field_text(path_node, 4096)?;
            let path = RelativePath::new(text.strip_prefix("./").unwrap_or(&text))
                .map_err(|_| ComposeYamlError::Unsupported)?;
            Ok(ComposeEnvFile {
                path,
                required,
                raw,
                source: self.source(path_node.span)?,
            })
        })?;
        merge_env_files(&mut service.env_files, declarations);
        Ok(())
    }

    fn profiles(
        &self,
        node: &Node<'_>,
        service: &mut ComposeService,
    ) -> Result<(), ComposeYamlError> {
        let Yaml::List(items) = &node.value else {
            return Err(ComposeYamlError::Unsupported);
        };
        let profiles = Self::available_fields(items, service, "profiles", |item| {
            let inputs = RefCell::new(BTreeSet::new());
            let profile = self.field_text_with_inputs(item, 256, &|name, _, contributes| {
                if contributes {
                    inputs.borrow_mut().insert(name.to_owned());
                }
            })?;
            let mut bytes = profile.bytes();
            if profile.len() < 2
                || !bytes
                    .next()
                    .is_some_and(|byte| byte.is_ascii_alphanumeric())
                || !bytes
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
            {
                return Err(ComposeYamlError::Unsupported.into());
            }
            Ok((profile, self.source(item.span)?, inputs.into_inner()))
        })?;
        for (profile, source, inputs) in profiles {
            service.profiles.insert(profile);
            service
                .profile_inputs
                .extend(inputs.into_iter().map(|name| (name, source.clone())));
        }
        Ok(())
    }
}

fn port_number(text: &str, allow_zero: bool) -> Result<u16, ComposeYamlError> {
    text.parse::<u16>()
        .ok()
        .filter(|value| {
            (allow_zero || *value > 0) && text.bytes().all(|byte| byte.is_ascii_digit())
        })
        .ok_or(ComposeYamlError::Unsupported)
}

fn published_range(text: Option<&str>) -> Result<(Option<u16>, Option<u16>), ComposeYamlError> {
    let Some(text) = text else {
        return Ok((None, None));
    };
    if let Some((start, end)) = text.split_once('-') {
        let start = port_number(start, false)?;
        let end = port_number(end, false)?;
        if start > end {
            return Err(ComposeYamlError::Unsupported);
        }
        Ok((Some(start), Some(end)))
    } else {
        Ok((Some(port_number(text, true)?), None))
    }
}

fn port_protocol(text: &str) -> Result<String, ComposeYamlError> {
    let protocol = text.to_ascii_lowercase();
    if !matches!(protocol.as_str(), "tcp" | "udp" | "sctp") {
        return Err(ComposeYamlError::Unsupported);
    }
    Ok(protocol)
}

fn port_ip(text: &str) -> Result<IpAddr, ComposeYamlError> {
    text.strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'))
        .unwrap_or(text)
        .parse()
        .map_err(|_| ComposeYamlError::Unsupported)
}

/// A container environment name as pinned Compose 2.40.3 accepts it:
/// `cluster.name`, `my-key` and `a/b` are all valid (Elasticsearch settings use
/// dotted names). Host interpolation names keep their own, stricter rule.
fn container_key(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.contains('=')
        && !name.chars().any(|c| c.is_control() || c.is_whitespace())
}
