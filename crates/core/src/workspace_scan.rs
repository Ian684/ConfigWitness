use crate::dockerfile::parse_dockerfile_env_selected;
use crate::python::parse_python_env_with_calls;
use crate::workspace::{Inventory, WorkspaceFile, check_cancel, inventory};
use crate::{
    CandidateStatus, ComposeYamlError, ConfigValue, Definition, DependencyEdge, DependencyGraph,
    DependencyKind, DiagnosticStatus, EvidenceKind, Finding, KeyId, LinkGuard, Platform,
    PrecedenceRules, PythonCast, PythonReadKind, RelativePath, Resolution, Rule, RuleCode,
    RuleExpr, RuleValue, Scalar, ScalarType, ScanLimits, Scenario, ScenarioVersion, ScopeKind,
    SecretPolicy, Severity, SourceSpan, StructuralFormat, UnknownReason, WorkspaceError,
    WorkspaceFileKind, WorkspaceIssue, WorkspaceIssueKind, evaluate_rules, parse_compose_dotenv,
    parse_structure, resolve_definitions,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::path::Path;

#[derive(Serialize)]
pub struct WorkspaceScan {
    pub schema_version: &'static str,
    pub scenario_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub analysis_id: String,
    pub files: Vec<WorkspaceFileSummary>,
    pub values: Vec<Resolution>,
    pub dependencies: Vec<DependencyEdge>,
    pub findings: Vec<Finding>,
    pub issues: Vec<WorkspaceIssue>,
    pub example_environment: Option<RelativePath>,
    #[serde(skip)]
    pub(crate) checked_rules: Vec<Rule>,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceFileSummary {
    pub path: RelativePath,
    pub kind: WorkspaceFileKind,
    pub observed_items: usize,
}

impl WorkspaceScan {
    pub fn dependency_graph(&self) -> Result<DependencyGraph, crate::GraphError> {
        DependencyGraph::new(
            self.values.iter().map(|value| value.key.clone()),
            self.dependencies.iter().cloned(),
            65536,
        )
    }

    pub fn add_rules(&mut self, rules: &[Rule]) -> Result<(), WorkspaceError> {
        if rules.is_empty() {
            return self.finish();
        }
        let resolutions: BTreeMap<_, _> = self
            .values
            .iter()
            .map(|resolution| (&resolution.key, resolution))
            .collect();
        let values = resolutions
            .values()
            .map(|resolution| (resolution.key.clone(), resolution.value.clone()))
            .collect();
        let mut findings = evaluate_rules(rules, &values);
        for finding in &mut findings {
            // Evidence can move without changing the identity of the rule result.
            let evidence = finding
                .keys
                .iter()
                .filter_map(|key| resolutions.get(key))
                .flat_map(|resolution| &resolution.candidates)
                .filter(|candidate| {
                    matches!(
                        candidate.status,
                        CandidateStatus::Selected | CandidateStatus::Contending
                    )
                })
                .map(|candidate| &candidate.definition.source);
            for source in evidence {
                if finding.sources.len() == 32 {
                    break;
                }
                if !finding.sources.contains(source) {
                    finding.sources.push(source.clone());
                }
            }
        }
        self.findings.extend(findings);
        self.checked_rules.extend_from_slice(rules);
        self.finish()
    }

    fn finish(&mut self) -> Result<(), WorkspaceError> {
        self.findings
            .sort_by(|left, right| left.fingerprint.cmp(&right.fingerprint));
        self.findings
            .dedup_by(|left, right| left.fingerprint == right.fingerprint);
        self.analysis_id.clear();
        let bytes = serde_json::to_vec(self).map_err(|_| WorkspaceError::AnalysisLimit)?;
        self.analysis_id = format!("{:x}", Sha256::digest(bytes));
        Ok(())
    }
}

impl Scenario {
    pub fn working_tree() -> Self {
        Self {
            schema_version: ScenarioVersion::V1,
            id: "workspace".to_owned(),
            root: None,
            revision: None,
            platform: match std::env::consts::OS {
                "windows" => Platform::Windows,
                "macos" => Platform::Macos,
                _ => Platform::Linux,
            },
            cwd: None,
            compose_files: Vec::new(),
            env_files: Vec::new(),
            profiles: Vec::new(),
            environment_ref: None,
            image_metadata_ref: None,
            entrypoint_mode: None,
            versions: BTreeMap::new(),
            assumptions: Vec::new(),
            limits: ScanLimits {
                files: NonZeroU32::new(4096).unwrap(),
                bytes_per_file: NonZeroU32::new(1024 * 1024).unwrap(),
                depth: NonZeroU32::new(32).unwrap(),
            },
            secret_policy: SecretPolicy::Symbolic,
        }
    }
}

/// Read and analyze a selected working tree without executing project code.
pub fn scan_workspace(root: &Path, scenario: &Scenario) -> Result<WorkspaceScan, WorkspaceError> {
    scan_workspace_until(root, scenario, &|| false)
}

/// Scan with cancellation checkpoints between filesystem and analysis operations.
pub fn scan_workspace_until(
    root: &Path,
    scenario: &Scenario,
    stop: &dyn Fn() -> bool,
) -> Result<WorkspaceScan, WorkspaceError> {
    check_cancel(stop)?;
    if scenario.revision.is_some() {
        return Err(WorkspaceError::UnsupportedScenario);
    }
    validate_scenario(scenario)?;
    let input = inventory(
        root,
        scenario.root.as_ref(),
        &scenario.compose_files,
        &scenario.env_files,
        &scenario.limits,
        stop,
    )?;
    scan_inventory_until(input, scenario, stop)
}

/// Analyze the embedded synthetic project with the same workspace adapters.
pub fn scan_demo() -> Result<WorkspaceScan, WorkspaceError> {
    let mut scenario = Scenario::working_tree();
    scenario.id = "synthetic-demo".to_owned();
    let mut files = BTreeMap::new();
    for (name, kind, text) in [
        (
            ".env.example",
            WorkspaceFileKind::EnvExample,
            include_str!("../embedded/fixtures/workspace/.env.example"),
        ),
        (
            "compose.yaml",
            WorkspaceFileKind::Compose,
            include_str!("../embedded/fixtures/workspace/compose.yaml"),
        ),
        (
            "settings example.py",
            WorkspaceFileKind::Python,
            include_str!("../embedded/fixtures/workspace/settings example.py"),
        ),
        (
            "app.py",
            WorkspaceFileKind::Python,
            include_str!("../embedded/fixtures/workspace/app.py"),
        ),
    ] {
        let path = RelativePath::new(name).map_err(|_| WorkspaceError::UnsupportedScenario)?;
        files.insert(
            path,
            WorkspaceFile {
                kind,
                text: text.to_owned(),
            },
        );
    }
    scan_inventory(
        Inventory {
            files,
            absent_env: BTreeSet::new(),
            issues: Vec::new(),
            max_file_bytes: 1024 * 1024,
        },
        &scenario,
    )
}

/// Check the scenario selector limits without accessing workspace files.
pub fn validate_scenario(scenario: &Scenario) -> Result<(), WorkspaceError> {
    if scenario.id.is_empty()
        || scenario.id.len() > 96
        || !scenario
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        || scenario.compose_files.len() > 32
        || scenario.env_files.len() > 32
    {
        return Err(WorkspaceError::UnsupportedScenario);
    }
    Ok(())
}

pub(crate) fn scan_inventory(
    input: Inventory,
    scenario: &Scenario,
) -> Result<WorkspaceScan, WorkspaceError> {
    scan_inventory_until(input, scenario, &|| false)
}

pub(crate) fn scan_inventory_until(
    mut input: Inventory,
    scenario: &Scenario,
    stop: &dyn Fn() -> bool,
) -> Result<WorkspaceScan, WorkspaceError> {
    check_cancel(stop)?;
    if scenario.entrypoint_mode.is_some()
        || scenario.versions.keys().any(|name| {
            !matches!(
                name.as_str(),
                "compose" | "python" | "pydantic-settings" | "dockerfile"
            )
        })
    {
        input.issues.push(WorkspaceIssue {
            kind: WorkspaceIssueKind::Scenario,
            path: None,
        });
    }
    let mut analysis = Analysis {
        scenario,
        stop,
        definitions: Vec::new(),
        rules: PrecedenceRules::new(),
        dependencies: Vec::new(),
        findings: Vec::new(),
        rules_to_check: Vec::new(),
        processes: BTreeMap::new(),
        declared_process_sources: BTreeMap::new(),
        inputs: BTreeMap::new(),
        files: BTreeMap::new(),
        issues: input.issues,
    };
    let example = cwd_file(scenario, ".env.example")?;
    let example_environment = (scenario.environment_ref.is_none()
        && input.files.contains_key(&example))
    .then_some(example);
    let host = match (&scenario.environment_ref, &example_environment) {
        (Some(path), _) => analysis.metadata(&input.files, path, false, input.max_file_bytes)?,
        (_, Some(path)) if analysis.supports("compose", "2.40.3") => {
            Some(analysis.example(path, &input.files[path].text, input.max_file_bytes)?)
        }
        (_, Some(path)) => {
            analysis.issue(path, WorkspaceIssueKind::Scenario);
            None
        }
        _ => Some(BTreeMap::new()),
    };
    if let Some(path) = &scenario.image_metadata_ref {
        check_cancel(stop)?;
        analysis.metadata(&input.files, path, true, input.max_file_bytes)?;
    }
    if let Some(host) = &host {
        check_cancel(stop)?;
        analysis.compose(
            &input.files,
            &input.absent_env,
            host,
            example_environment.is_none(),
        )?;
    }
    check_cancel(stop)?;
    analysis.collect_runtime_inputs()?;
    for (path, file) in &input.files {
        check_cancel(stop)?;
        let observed_items = match file.kind {
            WorkspaceFileKind::Python => analysis.python(path, &file.text, input.max_file_bytes)?,
            WorkspaceFileKind::Dockerfile => {
                analysis.dockerfile(path, &file.text, input.max_file_bytes)?
            }
            WorkspaceFileKind::Json | WorkspaceFileKind::Yaml | WorkspaceFileKind::Toml => {
                let format = match file.kind {
                    WorkspaceFileKind::Json => StructuralFormat::Json,
                    WorkspaceFileKind::Yaml => StructuralFormat::Yaml,
                    _ => StructuralFormat::Toml,
                };
                match parse_structure(format, &file.text, path, input.max_file_bytes) {
                    Ok(tree) => tree.nodes.len(),
                    Err(_) => {
                        analysis.issue(path, WorkspaceIssueKind::Parse);
                        0
                    }
                }
            }
            WorkspaceFileKind::EnvExample
            | WorkspaceFileKind::EnvFile
            | WorkspaceFileKind::Compose => continue,
        };
        analysis.files.insert(
            path.clone(),
            WorkspaceFileSummary {
                path: path.clone(),
                kind: file.kind,
                observed_items,
            },
        );
    }
    check_cancel(stop)?;
    let values = resolve_definitions(&analysis.definitions, &analysis.rules, &BTreeSet::new())
        .map_err(|_| WorkspaceError::AnalysisLimit)?;
    let mut output = WorkspaceScan {
        schema_version: "confsequence-scan/1",
        scenario_id: scenario.id.clone(),
        analysis_id: String::new(),
        files: analysis.files.into_values().collect(),
        values,
        dependencies: analysis.dependencies,
        findings: analysis.findings,
        issues: analysis.issues,
        example_environment: example_environment.filter(|_| host.is_some()),
        checked_rules: Vec::new(),
    };
    check_cancel(stop)?;
    let findings = crate::workspace_findings::findings(&output)?;
    output.findings.extend(findings);
    check_cancel(stop)?;
    output.add_rules(&analysis.rules_to_check)?;
    check_cancel(stop)?;
    Ok(output)
}

struct Analysis<'a> {
    scenario: &'a Scenario,
    stop: &'a dyn Fn() -> bool,
    definitions: Vec<Definition>,
    rules: PrecedenceRules,
    dependencies: Vec<DependencyEdge>,
    findings: Vec<Finding>,
    rules_to_check: Vec<Rule>,
    processes: BTreeMap<RelativePath, (String, SourceSpan)>,
    declared_process_sources: BTreeMap<KeyId, SourceSpan>,
    inputs: BTreeMap<KeyId, ConfigValue>,
    files: BTreeMap<RelativePath, WorkspaceFileSummary>,
    issues: Vec<WorkspaceIssue>,
}

impl Analysis<'_> {
    fn supports(&self, name: &str, supported: &str) -> bool {
        self.scenario
            .versions
            .get(name)
            .is_none_or(|version| version == supported)
    }

    fn issue(&mut self, path: &RelativePath, kind: WorkspaceIssueKind) {
        if self.issues.len() < 4096 {
            self.issues.push(WorkspaceIssue {
                kind,
                path: Some(path.clone()),
            });
        }
    }

    fn add(
        &mut self,
        key: KeyId,
        value: ConfigValue,
        mut source: SourceSpan,
        (rule, priority): (&str, u16),
        adapter_version: &str,
        evidence: EvidenceKind,
    ) -> Result<(), WorkspaceError> {
        if self.definitions.len() >= 32768 {
            return Err(WorkspaceError::AnalysisLimit);
        }
        self.rules
            .entry(key.scope)
            .or_default()
            .insert(rule.to_owned(), priority);
        source.revision.clone_from(&self.scenario.revision);
        self.definitions.push(Definition {
            key,
            value,
            source,
            precedence_rule: rule.to_owned(),
            adapter_version: adapter_version.to_owned(),
            evidence,
        });
        Ok(())
    }

    fn host_key(&self, name: &str) -> KeyId {
        key(ScopeKind::HostInterpolation, &self.scenario.id, name)
    }

    fn metadata(
        &mut self,
        files: &BTreeMap<RelativePath, WorkspaceFile>,
        path: &RelativePath,
        image: bool,
        limit: usize,
    ) -> Result<Option<BTreeMap<String, ConfigValue>>, WorkspaceError> {
        let Some(file) = files
            .get(path)
            .filter(|file| file.kind == WorkspaceFileKind::Json)
        else {
            self.issue(path, WorkspaceIssueKind::Scenario);
            return Ok(None);
        };
        let values =
            crate::environment::parse_metadata(&file.text, path, &self.scenario.id, image, limit);
        let Ok(values) = values else {
            self.issue(path, WorkspaceIssueKind::Scenario);
            return Ok(None);
        };
        let mut host = BTreeMap::new();
        self.processes.extend(values.processes);
        for (key, value, source) in values.bindings {
            check_cancel(self.stop)?;
            if key.scope == ScopeKind::HostInterpolation {
                host.insert(key.name.clone(), value.clone());
            }
            if key.scope == ScopeKind::Process {
                self.declared_process_sources
                    .insert(key.clone(), source.clone());
            }
            let rule = if image {
                ("scenario/image-metadata", 0)
            } else {
                ("scenario/environment", 1)
            };
            self.add(
                key,
                value,
                source,
                rule,
                "scenario-environment/1",
                EvidenceKind::Assumed,
            )?;
        }
        Ok(Some(host))
    }

    fn collect_runtime_inputs(&mut self) -> Result<(), WorkspaceError> {
        let selected: Vec<_> = self
            .definitions
            .iter()
            .filter(|definition| {
                definition.key.scope == ScopeKind::Process
                    || (!self.processes.is_empty()
                        && definition.key.scope == ScopeKind::ContainerRuntime)
            })
            .cloned()
            .collect();
        self.inputs = resolve_definitions(&selected, &self.rules, &BTreeSet::new())
            .map_err(|_| WorkspaceError::AnalysisLimit)?
            .into_iter()
            .map(|value| (value.key, value.value))
            .collect();
        Ok(())
    }

    fn process_value(
        &mut self,
        path: &RelativePath,
        input: &KeyId,
    ) -> Result<ConfigValue, WorkspaceError> {
        if let Some(value) = self.inputs.get(input) {
            return Ok(value.clone());
        }
        let Some((owner, source)) = self.processes.get(path).cloned() else {
            return Ok(unknown());
        };
        let runtime = key(ScopeKind::ContainerRuntime, &owner, &input.name);
        let known = self.inputs.contains_key(&runtime);
        let value = self.inputs.get(&runtime).cloned().unwrap_or_else(unknown);
        self.edge(
            runtime,
            input.clone(),
            DependencyKind::FlowsTo,
            source.clone(),
            known,
        )?;
        if let Some(edge) = self.dependencies.last_mut() {
            edge.evidence = EvidenceKind::Assumed;
        }
        self.add(
            input.clone(),
            value.clone(),
            source,
            ("scenario/container-process", 0),
            "scenario-environment/1",
            EvidenceKind::Assumed,
        )?;
        self.inputs.insert(input.clone(), value.clone());
        Ok(value)
    }

    fn check(
        &mut self,
        (code, id): (RuleCode, &str),
        mut source: SourceSpan,
        when: Option<RuleExpr>,
        requires: RuleExpr,
    ) {
        source.revision.clone_from(&self.scenario.revision);
        self.rules_to_check.push(Rule {
            id: id.to_owned(),
            code,
            severity: Severity::Warning,
            when,
            requires,
            source: Some(source),
        });
    }

    fn example(
        &mut self,
        path: &RelativePath,
        text: &str,
        limit: usize,
    ) -> Result<BTreeMap<String, ConfigValue>, WorkspaceError> {
        let mut host = BTreeMap::new();
        let empty = BTreeMap::new();
        match parse_compose_dotenv(text, path, &empty, &BTreeSet::new(), limit) {
            Ok(parsed) => {
                if !parsed.issues.is_empty() {
                    self.issue(path, WorkspaceIssueKind::Parse);
                }
                self.files.insert(
                    path.clone(),
                    WorkspaceFileSummary {
                        path: path.clone(),
                        kind: WorkspaceFileKind::EnvExample,
                        observed_items: parsed.bindings.len(),
                    },
                );
                for (index, binding) in parsed.bindings.into_iter().enumerate() {
                    check_cancel(self.stop)?;
                    if matches!(binding.value, ConfigValue::Missing {}) {
                        continue;
                    }
                    let priority =
                        u16::try_from(index).map_err(|_| WorkspaceError::AnalysisLimit)?;
                    self.add(
                        self.host_key(&binding.key),
                        binding.value.clone(),
                        binding.source,
                        (&format!("example-dotenv/{index}"), priority),
                        "compose-dotenv/1",
                        EvidenceKind::Assumed,
                    )?;
                    host.insert(binding.key, binding.value);
                }
            }
            Err(_) => self.issue(path, WorkspaceIssueKind::Parse),
        }
        Ok(host)
    }

    fn compose(
        &mut self,
        files: &BTreeMap<RelativePath, crate::workspace::WorkspaceFile>,
        absent_env: &BTreeSet<RelativePath>,
        host: &BTreeMap<String, ConfigValue>,
        partial_host: bool,
    ) -> Result<(), WorkspaceError> {
        let chosen = if self.scenario.compose_files.is_empty() {
            self.choose_compose(files)?
        } else {
            self.scenario.compose_files.clone()
        };
        if chosen.is_empty() {
            return Ok(());
        }
        if !self.supports("compose", "2.40.3") {
            self.issue(&chosen[0], WorkspaceIssueKind::Scenario);
            return Ok(());
        }
        let mut layers = Vec::new();
        for path in &chosen {
            if let Some(file) = files.get(path) {
                layers.push((path, file.text.as_str()));
                self.files.insert(
                    path.clone(),
                    WorkspaceFileSummary {
                        path: path.clone(),
                        kind: WorkspaceFileKind::Compose,
                        observed_items: 0,
                    },
                );
            } else {
                self.issue(path, WorkspaceIssueKind::Read);
            }
        }
        if layers.len() != chosen.len() {
            return Ok(());
        }
        let document = match crate::compose_yaml::parse_compose_files_with_host_policy(
            &layers,
            host,
            partial_host,
            1024 * 1024,
        ) {
            Ok(document) => document,
            Err(ComposeYamlError::RequiredHostInput { name, source }) => {
                self.compose_required_input(&name, source, host.contains_key(&name));
                return Ok(());
            }
            Err(_) => {
                self.issue(&chosen[0], WorkspaceIssueKind::Parse);
                return Ok(());
            }
        };
        let profiles = self.scenario.profiles.iter().cloned().collect();
        let compose_base = chosen[0]
            .as_str()
            .rsplit_once('/')
            .and_then(|(parent, _)| RelativePath::new(parent).ok());
        let mut supplied_env: BTreeMap<_, _> = self
            .scenario
            .env_files
            .iter()
            .filter_map(|path| {
                files
                    .get(path)
                    .map(|file| (path.clone(), Some(file.text.as_str())))
            })
            .collect();
        for path in &self.scenario.env_files {
            if supplied_env.contains_key(path) {
                self.files
                    .entry(path.clone())
                    .or_insert(WorkspaceFileSummary {
                        path: path.clone(),
                        kind: files[path].kind,
                        observed_items: 0,
                    });
            } else if absent_env.contains(path) {
                supplied_env.insert(path.clone(), None);
            } else {
                self.issue(path, WorkspaceIssueKind::Read);
            }
        }
        for (name, service) in document.services {
            check_cancel(self.stop)?;
            for (input, source) in &service.profile_inputs {
                self.edge(
                    self.host_key(input),
                    key(ScopeKind::Service, &name, "profile/selection"),
                    DependencyKind::Guards,
                    source.clone(),
                    true,
                )?;
            }
            let profile_unknown = service.coverage_gaps.contains(&"profiles");
            let enabled = !profile_unknown && service.enabled_by_profiles(&profiles);
            for (setting, binding) in &service.environment {
                for (reference, source) in &binding.validation_inputs {
                    if !enabled
                        || source != &binding.source
                        || !binding.host_references.contains(reference)
                    {
                        self.edge(
                            self.host_key(reference),
                            key(ScopeKind::Service, &name, setting),
                            DependencyKind::Constraint,
                            source.clone(),
                            true,
                        )?;
                    }
                }
            }
            if profile_unknown || (enabled && !service.coverage_gaps.is_empty()) {
                self.issue(&chosen[0], WorkspaceIssueKind::UnsupportedSource);
            }
            if !enabled {
                continue;
            }
            let service_bindings = match service.resolve_environment(
                compose_base.as_ref(),
                &supplied_env,
                host,
                &BTreeSet::new(),
                1024 * 1024,
            ) {
                Ok(bindings) => bindings,
                Err(crate::ComposeYamlError::EnvFileUnavailable(path)) => {
                    self.issue(&path, WorkspaceIssueKind::UnsupportedSource);
                    service.environment
                }
                Err(crate::ComposeYamlError::EnvFileInvalid(source)) => {
                    self.issue(&source.path, WorkspaceIssueKind::Parse);
                    service.environment
                }
                Err(crate::ComposeYamlError::RequiredHostInput { name, source }) => {
                    self.compose_required_input(&name, source, host.contains_key(&name));
                    service.environment
                }
                Err(crate::ComposeYamlError::Limit) => {
                    self.issue(&chosen[0], WorkspaceIssueKind::Limit);
                    service.environment
                }
                Err(_) => {
                    self.issue(&chosen[0], WorkspaceIssueKind::UnsupportedSource);
                    service.environment
                }
            };
            let runtime = crate::resolve_container_environment(
                None,
                &service_bindings,
                &BTreeMap::new(),
                &BTreeSet::new(),
            );
            for (name_key, binding) in service_bindings {
                check_cancel(self.stop)?;
                let service_key = key(ScopeKind::Service, &name, &name_key);
                for source in binding.shadowed {
                    self.add(
                        service_key.clone(),
                        unknown(),
                        source,
                        ("compose/overridden", 0),
                        "compose/2.40.3",
                        EvidenceKind::Observed,
                    )?;
                }
                for reference in &binding.host_references {
                    let kind = if binding.host_guards.contains(reference) {
                        DependencyKind::Guards
                    } else if supplied_env.contains_key(&binding.source.path) {
                        DependencyKind::FlowsTo
                    } else {
                        DependencyKind::References
                    };
                    self.edge(
                        self.host_key(reference),
                        service_key.clone(),
                        kind,
                        binding.source.clone(),
                        true,
                    )?;
                }
                if let Some(file) = self.files.get_mut(&binding.source.path) {
                    file.observed_items += 1;
                }
                self.add(
                    service_key.clone(),
                    binding.value,
                    binding.source,
                    ("compose/environment", 1),
                    "compose/2.40.3",
                    EvidenceKind::Derived,
                )?;
                if let Some(container) = runtime.bindings.get(&name_key) {
                    let runtime_key = key(ScopeKind::ContainerRuntime, &name, &name_key);
                    self.edge(
                        service_key,
                        runtime_key.clone(),
                        DependencyKind::FlowsTo,
                        container.source.clone(),
                        true,
                    )?;
                    self.add(
                        runtime_key,
                        container.value.clone(),
                        container.source.clone(),
                        ("compose/container-environment", 1),
                        "compose/2.40.3",
                        EvidenceKind::Derived,
                    )?;
                }
            }
            for port in service.ports {
                check_cancel(self.stop)?;
                let target = key(
                    ScopeKind::Service,
                    &name,
                    &format!("port/{}/{}", port.protocol, port.target),
                );
                self.add(
                    target.clone(),
                    integer(port.target),
                    port.source.clone(),
                    ("compose/target-port", 1),
                    "compose/2.40.3",
                    EvidenceKind::Observed,
                )?;
                let binding_key = if let Some(published) = port.published {
                    let address = port
                        .host_ip
                        .map_or_else(|| "*".to_owned(), |ip| ip.to_string());
                    let range = port
                        .published_end
                        .map_or_else(|| published.to_string(), |end| format!("{published}-{end}"));
                    let published_key = key(
                        ScopeKind::HostInterpolation,
                        &name,
                        &format!("published/{address}/{}/{range}", port.protocol),
                    );
                    let value = if port.published_end.is_some() {
                        ConfigValue::Known {
                            value: Scalar::String(range),
                        }
                    } else {
                        integer(published)
                    };
                    self.add(
                        published_key.clone(),
                        value,
                        port.source.clone(),
                        ("compose/published-port", 1),
                        "compose/2.40.3",
                        EvidenceKind::Observed,
                    )?;
                    self.edge(
                        target,
                        published_key.clone(),
                        DependencyKind::FlowsTo,
                        port.source.clone(),
                        true,
                    )?;
                    published_key
                } else {
                    target
                };
                // Short syntax expands as one string before Compose separates its fields.
                // The edge identifies the resulting port declaration at that source span.
                for (input, role) in port.host_inputs {
                    let kind = if role == crate::compose::ReferenceRole::Condition {
                        DependencyKind::Guards
                    } else {
                        DependencyKind::FlowsTo
                    };
                    self.edge(
                        self.host_key(&input),
                        binding_key.clone(),
                        kind,
                        port.source.clone(),
                        true,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn compose_required_input(&mut self, name: &str, mut source: SourceSpan, declared: bool) {
        self.issue(&source.path, WorkspaceIssueKind::Parse);
        source.revision.clone_from(&self.scenario.revision);
        let (status, severity) = if declared {
            (DiagnosticStatus::ProvenInModel, Severity::Error)
        } else {
            (DiagnosticStatus::Inconclusive, Severity::Note)
        };
        let key = self.host_key(name);
        if crate::rules::validate_key(&key).is_ok() {
            self.findings.push(Finding::new(
                RuleCode::CW004,
                "compose-required-input",
                status,
                severity,
                vec![key],
                vec![source],
            ));
        }
    }

    fn choose_compose(
        &self,
        files: &BTreeMap<RelativePath, crate::workspace::WorkspaceFile>,
    ) -> Result<Vec<RelativePath>, WorkspaceError> {
        for (base, overlay) in [
            ("compose.yaml", "compose.override.yaml"),
            ("compose.yml", "compose.override.yml"),
            ("docker-compose.yml", "docker-compose.override.yml"),
            ("docker-compose.yaml", "docker-compose.override.yaml"),
        ] {
            let base = cwd_file(self.scenario, base)?;
            if files.contains_key(&base) {
                let overlay = cwd_file(self.scenario, overlay)?;
                let mut chosen = vec![base];
                if files.contains_key(&overlay) {
                    chosen.push(overlay);
                }
                return Ok(chosen);
            }
        }
        Ok(Vec::new())
    }

    fn python(
        &mut self,
        path: &RelativePath,
        text: &str,
        limit: usize,
    ) -> Result<usize, WorkspaceError> {
        if !self.supports("python", "3.12.10") {
            self.issue(path, WorkspaceIssueKind::Scenario);
            return Ok(0);
        }
        let Ok((document, direct_reads)) = parse_python_env_with_calls(text, path, limit) else {
            self.issue(path, WorkspaceIssueKind::Parse);
            return Ok(0);
        };
        let mut count = 0;
        if !document.coverage_gaps.is_empty() {
            self.issue(path, WorkspaceIssueKind::UnsupportedSource);
        }
        let guard_defaults: BTreeMap<_, _> = document
            .reads
            .iter()
            .filter_map(|read| {
                let truthy = match (&read.kind, &read.default) {
                    (PythonReadKind::EnvironSubscript, _) => return None,
                    (_, ConfigValue::Null {}) => false,
                    (
                        _,
                        ConfigValue::Known {
                            value: Scalar::String(value),
                        },
                    ) => !value.is_empty(),
                    (
                        _,
                        ConfigValue::Known {
                            value: Scalar::Integer(value),
                        },
                    ) => *value != 0,
                    (
                        _,
                        ConfigValue::Known {
                            value: Scalar::Boolean(value),
                        },
                    ) => *value,
                    _ => return None,
                };
                Some((read.source.bytes().start, truthy))
            })
            .collect();
        for read in document.reads {
            check_cancel(self.stop)?;
            let Some(name) = read.key else {
                self.issue(path, WorkspaceIssueKind::UnsupportedSource);
                continue;
            };
            let owner = read.function.as_ref().map(|name| format!("{path}#{name}"));
            let input = key(ScopeKind::Process, path.as_str(), &name);
            let consumer = key(
                if owner.is_some() {
                    ScopeKind::Function
                } else {
                    ScopeKind::AppSettings
                },
                owner.as_deref().unwrap_or(path.as_str()),
                &name,
            );
            let observed = self.process_value(path, &input)?;
            let resolved = if owner.is_none() && read.guard.is_none() {
                match observed {
                    ConfigValue::Missing {} if read.kind != PythonReadKind::EnvironSubscript => {
                        cast_python(read.default.clone(), read.cast)
                    }
                    observed => cast_python(observed, read.cast),
                }
            } else {
                unknown()
            };
            self.edge(
                input.clone(),
                consumer.clone(),
                DependencyKind::Consumes,
                read.source.clone(),
                read.guard.is_none(),
            )?;
            if read.kind == PythonReadKind::EnvironSubscript {
                let when = read.guard.as_ref().and_then(|guard| {
                    guard.condition_cast.is_none().then(|| {
                        let condition =
                            key(ScopeKind::Process, path.as_str(), &guard.condition_key);
                        let term = RuleExpr::Truthy {
                            value: RuleValue::Key {
                                key: condition.clone(),
                            },
                        };
                        let term = match guard_defaults.get(&guard.condition_source.bytes().start) {
                            Some(true) => RuleExpr::Or {
                                terms: vec![
                                    RuleExpr::Not {
                                        term: Box::new(RuleExpr::Exists { key: condition }),
                                    },
                                    term,
                                ],
                            },
                            Some(false) => RuleExpr::And {
                                terms: vec![RuleExpr::Exists { key: condition }, term],
                            },
                            None => term,
                        };
                        if guard.truthy {
                            term
                        } else {
                            RuleExpr::Not {
                                term: Box::new(term),
                            }
                        }
                    })
                });
                if (read.function.is_none() || direct_reads.contains(&read.source.bytes().start))
                    && (read.guard.is_none() || when.is_some())
                {
                    self.check(
                        (RuleCode::CW001, "python-environ-subscript"),
                        read.source.clone(),
                        when,
                        RuleExpr::Exists { key: input },
                    );
                }
            }
            if let Some(guard) = read.guard {
                let condition = key(ScopeKind::Process, path.as_str(), &guard.condition_key);
                self.edge(
                    condition,
                    consumer.clone(),
                    DependencyKind::Guards,
                    guard.condition_source,
                    false,
                )?;
            }
            self.add(
                consumer.clone(),
                read.default,
                read.source.clone(),
                ("python/declared-default", 1),
                "python/3.12.10",
                EvidenceKind::Observed,
            )?;
            self.add(
                consumer,
                resolved,
                read.source,
                ("python/environment-read", 2),
                "python/3.12.10",
                EvidenceKind::Derived,
            )?;
            count += 1;
        }
        let windows = self.scenario.platform == Platform::Windows;
        let folded = if document.settings.iter().any(|class| {
            class.case_sensitive == Some(false) || (windows && class.case_sensitive == Some(true))
        }) {
            self.folded_process_names(path)
        } else {
            BTreeMap::new()
        };
        for class in document.settings {
            check_cancel(self.stop)?;
            if !self.supports("pydantic-settings", "2.10.1") {
                self.issue(path, WorkspaceIssueKind::Scenario);
                break;
            }
            if !class.coverage_gaps.is_empty() {
                self.issue(path, WorkspaceIssueKind::UnsupportedSource);
            }
            let owner = format!("{path}#{}", class.class_name);
            let windows_exact = windows && class.case_sensitive == Some(true);
            let folded_lookup = windows_exact || class.case_sensitive == Some(false);
            for field in class.fields {
                check_cancel(self.stop)?;
                let settings = key(ScopeKind::AppSettings, &owner, &field.name);
                let mut ambiguous = BTreeSet::new();
                let process_keys: Vec<_> = field
                    .environment_names
                    .iter()
                    // Pinned Pydantic looks up exact aliases in CPython's uppercase Windows snapshot.
                    .filter(|name| {
                        !windows_exact
                            || !name.is_ascii()
                            || !name.bytes().any(|byte| byte.is_ascii_lowercase())
                    })
                    .enumerate()
                    .map(|(index, name)| {
                        let mut input = key(ScopeKind::Process, path.as_str(), name);
                        if folded_lookup {
                            match folded.get(&name.to_ascii_lowercase()) {
                                Some(Some(spelling)) => input.name.clone_from(spelling),
                                Some(None) => {
                                    ambiguous.insert(index);
                                }
                                None => {}
                            }
                        }
                        input
                    })
                    .collect();
                if class.coverage_gaps.is_empty() {
                    if matches!(field.default, ConfigValue::Missing {}) && !process_keys.is_empty()
                    {
                        self.check(
                            (RuleCode::CW001, "pydantic-required-field"),
                            field.source.clone(),
                            None,
                            RuleExpr::Or {
                                terms: process_keys
                                    .iter()
                                    .cloned()
                                    .chain(std::iter::once(key(
                                        ScopeKind::AppSettings,
                                        &format!("{owner}#constructor"),
                                        &field.name,
                                    )))
                                    .map(|key| RuleExpr::Exists { key })
                                    .collect(),
                            },
                        );
                    }
                    if field.kind == Some("string")
                        && matches!(
                            field.default,
                            ConfigValue::Known {
                                value: Scalar::Integer(_) | Scalar::Boolean(_)
                            }
                        )
                    {
                        self.check(
                            (RuleCode::CW002, "pydantic-declared-string-default"),
                            field.source.clone(),
                            None,
                            RuleExpr::IsType {
                                value: RuleValue::Key {
                                    key: settings.clone(),
                                },
                                expected: ScalarType::String,
                            },
                        );
                    }
                }
                let explicit_environment = !ambiguous.is_empty()
                    || process_keys
                        .iter()
                        .any(|key| self.declared_process_sources.contains_key(key));
                let supported_case = match class.case_sensitive {
                    Some(true) if !windows => true,
                    Some(_) => field.environment_names.iter().all(|name| name.is_ascii()),
                    None => false,
                };
                let environment = if explicit_environment
                    && class.coverage_gaps.is_empty()
                    && field.kind.is_some()
                    && supported_case
                {
                    self.pydantic_environment(
                        &process_keys,
                        &ambiguous,
                        class.env_ignore_empty == Some(true),
                    )
                    .map(|(index, raw, source)| {
                        let rejected = rejected_pydantic_text(&raw, field.kind);
                        let value = coerce_pydantic_text(raw, field.kind);
                        if let Some(input_source) = &source
                            && rejected
                        {
                            let mut evidence = vec![field.source.clone(), input_source.clone()];
                            for span in &mut evidence {
                                span.revision.clone_from(&self.scenario.revision);
                            }
                            self.findings.push(Finding::new(
                                RuleCode::CW002,
                                "pydantic-declared-environment-format",
                                DiagnosticStatus::ProvenInModel,
                                Severity::Error,
                                vec![settings.clone(), process_keys[index].clone()],
                                evidence,
                            ));
                        } else if source.is_some() && matches!(value, ConfigValue::Unknown { .. }) {
                            self.issue(path, WorkspaceIssueKind::UnsupportedSource);
                        }
                        (index, value, source)
                    })
                } else if explicit_environment {
                    self.issue(path, WorkspaceIssueKind::UnsupportedSource);
                    Some((
                        0,
                        ConfigValue::Unknown {
                            reason: UnknownReason::Unsupported,
                        },
                        None,
                    ))
                } else {
                    None
                };
                let default = if class.coverage_gaps.is_empty() {
                    coerce_pydantic_text(field.default, field.kind)
                } else {
                    field.default
                };
                if environment.is_none() && matches!(default, ConfigValue::Unknown { .. }) {
                    self.issue(path, WorkspaceIssueKind::UnsupportedSource);
                }
                let integer_environment = environment.as_ref().is_some_and(|(_, value, _)| {
                    matches!(
                        value,
                        ConfigValue::Known {
                            value: Scalar::Integer(_)
                        }
                    )
                });
                if class.coverage_gaps.is_empty()
                    && (field.integer_minimum.is_some() || field.integer_maximum.is_some())
                    && (integer_environment
                        || matches!(
                            default,
                            ConfigValue::Known {
                                value: Scalar::Integer(_)
                            }
                        ))
                {
                    let rule_id = if integer_environment {
                        "pydantic-declared-environment-range"
                    } else {
                        "pydantic-declared-default-range"
                    };
                    self.check(
                        (RuleCode::CW002, rule_id),
                        field.source.clone(),
                        None,
                        RuleExpr::Range {
                            value: RuleValue::Key {
                                key: settings.clone(),
                            },
                            minimum: field.integer_minimum.unwrap_or(i64::MIN),
                            maximum: field.integer_maximum.unwrap_or(i64::MAX),
                        },
                    );
                }
                for (index, input) in process_keys.into_iter().enumerate() {
                    self.process_value(path, &input)?;
                    self.edge(
                        input,
                        settings.clone(),
                        DependencyKind::Consumes,
                        field.source.clone(),
                        true,
                    )?;
                    if let Some((selected, value, source)) = &environment
                        && let Some(edge) = self.dependencies.last_mut()
                    {
                        let certain = source.is_some()
                            && !(class.env_ignore_empty == Some(true)
                                && matches!(value, ConfigValue::Redacted {}));
                        edge.guard = match index.cmp(selected) {
                            std::cmp::Ordering::Equal if certain => LinkGuard::TrueInModel,
                            std::cmp::Ordering::Greater if certain => LinkGuard::FalseInModel,
                            _ => LinkGuard::Unknown,
                        };
                    }
                }
                if let Some((_, value, source)) = environment {
                    self.add(
                        settings.clone(),
                        value,
                        source.unwrap_or_else(|| field.source.clone()),
                        ("pydantic/declared-environment", 2),
                        "pydantic-settings/2.10.1",
                        EvidenceKind::Derived,
                    )?;
                }
                self.add(
                    settings,
                    default,
                    field.source,
                    ("pydantic/declared-default", 1),
                    "pydantic-settings/2.10.1",
                    EvidenceKind::Observed,
                )?;
                count += 1;
            }
        }
        Ok(count)
    }

    fn pydantic_environment(
        &self,
        names: &[KeyId],
        ambiguous: &BTreeSet<usize>,
        ignore_empty: bool,
    ) -> Option<(usize, ConfigValue, Option<SourceSpan>)> {
        for (index, input) in names.iter().enumerate() {
            if ambiguous.contains(&index) {
                return Some((index, unknown(), None));
            }
            let Some(source) = self.declared_process_sources.get(input) else {
                return Some((index, unknown(), None));
            };
            match self.inputs.get(input) {
                Some(ConfigValue::Missing {}) => {}
                Some(ConfigValue::Known {
                    value: Scalar::String(value),
                }) if ignore_empty && value.is_empty() => {}
                Some(value) => return Some((index, value.clone(), Some(source.clone()))),
                None => return Some((index, unknown(), None)),
            }
        }
        None
    }

    fn folded_process_names(&self, path: &RelativePath) -> BTreeMap<String, Option<String>> {
        let mut names = BTreeMap::new();
        let first = key(ScopeKind::Process, path.as_str(), "");
        for (input, _) in self.declared_process_sources.range(first..) {
            if input.scope != ScopeKind::Process || input.owner != path.as_str() {
                break;
            }
            if input.name.is_ascii() {
                names
                    .entry(input.name.to_ascii_lowercase())
                    .and_modify(|spelling| *spelling = None)
                    .or_insert_with(|| Some(input.name.clone()));
            }
        }
        names
    }

    fn dockerfile(
        &mut self,
        path: &RelativePath,
        text: &str,
        limit: usize,
    ) -> Result<usize, WorkspaceError> {
        if !self.supports("dockerfile", "1") {
            self.issue(path, WorkspaceIssueKind::Scenario);
            return Ok(0);
        }
        let Ok(environment) =
            parse_dockerfile_env_selected(text, path, None, &BTreeMap::new(), limit)
        else {
            self.issue(path, WorkspaceIssueKind::UnsupportedSource);
            return Ok(0);
        };
        let count = environment.environment.len();
        if !environment.base_environment_complete {
            self.issue(path, WorkspaceIssueKind::UnsupportedSource);
        }
        for (name, binding) in environment.environment {
            check_cancel(self.stop)?;
            self.add(
                key(ScopeKind::ContainerRuntime, path.as_str(), &name),
                binding.value,
                binding.source,
                ("dockerfile/image-env", 1),
                "dockerfile/1",
                EvidenceKind::Observed,
            )?;
        }
        Ok(count)
    }

    fn edge(
        &mut self,
        from: KeyId,
        to: KeyId,
        kind: DependencyKind,
        mut source: SourceSpan,
        certain: bool,
    ) -> Result<(), WorkspaceError> {
        if self.dependencies.len() >= 32768 {
            return Err(WorkspaceError::AnalysisLimit);
        }
        source.revision.clone_from(&self.scenario.revision);
        self.dependencies.push(DependencyEdge {
            from,
            to,
            kind,
            source,
            evidence: EvidenceKind::Derived,
            guard: if certain {
                LinkGuard::Always
            } else {
                LinkGuard::Unknown
            },
        });
        Ok(())
    }
}

fn cwd_file(scenario: &Scenario, name: &str) -> Result<RelativePath, WorkspaceError> {
    let path = scenario
        .cwd
        .as_ref()
        .map_or_else(|| name.to_owned(), |cwd| format!("{cwd}/{name}"));
    RelativePath::new(path).map_err(|_| WorkspaceError::UnsupportedScenario)
}

fn key(scope: ScopeKind, owner: &str, name: &str) -> KeyId {
    KeyId {
        scope,
        owner: owner.to_owned(),
        name: name.to_owned(),
    }
}

fn unknown() -> ConfigValue {
    ConfigValue::Unknown {
        reason: UnknownReason::Unavailable,
    }
}

fn parse_ascii_decimal(text: &str) -> Option<i64> {
    if !text.contains('_') {
        return text.parse().ok();
    }
    if text.starts_with('_')
        || text.ends_with('_')
        || text
            .as_bytes()
            .windows(3)
            .any(|part| part[1] == b'_' && !(part[0].is_ascii_digit() && part[2].is_ascii_digit()))
    {
        return None;
    }
    text.replace('_', "").parse().ok()
}

fn parse_python_decimal(text: &str) -> Option<i64> {
    let text = text.trim();
    let normalized;
    let ascii = if text.is_ascii() {
        text
    } else {
        normalized = text
            .chars()
            .map(python_decimal_as_ascii)
            .collect::<Option<String>>()?;
        &normalized
    };
    // CPython 3.12's default cap counts digits, including leading zeros.
    if ascii.bytes().filter(u8::is_ascii_digit).count() > 4300 {
        return None;
    }
    parse_ascii_decimal(ascii)
}

fn python_decimal_as_ascii(character: char) -> Option<char> {
    if character.is_ascii() {
        return Some(character);
    }
    // Unicode 15.0 decimal-digit zeroes from CPython 3.12's unicodedata.decimal.
    // Each entry starts a consecutive run of ten decimal digits.
    const ZEROES: [u32; 67] = [
        0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6,
        0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0,
        0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0,
        0xAA50, 0xABF0, 0xFF10, 0x104A0, 0x10D30, 0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0,
        0x11450, 0x114D0, 0x11650, 0x116C0, 0x11730, 0x118E0, 0x11950, 0x11C50, 0x11D50, 0x11DA0,
        0x11F50, 0x16A60, 0x16AC0, 0x16B50, 0x1D7CE, 0x1D7D8, 0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1E140,
        0x1E2F0, 0x1E4F0, 0x1E950, 0x1FBF0,
    ];
    let codepoint = u32::from(character);
    let block = ZEROES
        .partition_point(|&zero| zero <= codepoint)
        .checked_sub(1)?;
    char::from_digit(codepoint - ZEROES[block], 10)
}

fn parse_pydantic_decimal(text: &str) -> Option<i64> {
    let text = text.trim();
    match text.split_once('.') {
        Some((integer, fraction))
            if !fraction.is_empty() && fraction.bytes().all(|byte| byte == b'0') =>
        {
            parse_ascii_decimal(integer)
        }
        Some(_) => None,
        None => parse_ascii_decimal(text),
    }
}

fn coerce_pydantic_text(value: ConfigValue, kind: Option<&str>) -> ConfigValue {
    let ConfigValue::Known {
        value: Scalar::String(text),
    } = &value
    else {
        return value;
    };
    let scalar = match kind {
        Some("integer") => parse_pydantic_decimal(text).map(Scalar::Integer),
        Some("boolean") => pydantic_boolean(text).map(Scalar::Boolean),
        _ => return value,
    };
    scalar.map_or(
        ConfigValue::Unknown {
            reason: UnknownReason::Unsupported,
        },
        |value| ConfigValue::Known { value },
    )
}

fn rejected_pydantic_text(value: &ConfigValue, kind: Option<&str>) -> bool {
    let ConfigValue::Known {
        value: Scalar::String(text),
    } = value
    else {
        return false;
    };
    match kind {
        Some("boolean") => pydantic_boolean(text).is_none(),
        // The pinned integer parser accepts decimal syntax after cleaning. Keep
        // numeric forms outside our exact representation inconclusive.
        Some("integer") => {
            let text = text.trim();
            text.is_empty()
                || text.bytes().any(|byte| {
                    byte.is_ascii()
                        && !byte.is_ascii_digit()
                        && !matches!(byte, b'+' | b'-' | b'.' | b'_')
                })
        }
        _ => false,
    }
}

fn pydantic_boolean(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "1" | "on" | "t" | "true" | "y" | "yes" => Some(true),
        "0" | "off" | "f" | "false" | "n" | "no" => Some(false),
        _ => None,
    }
}

fn cast_python(value: ConfigValue, cast: Option<PythonCast>) -> ConfigValue {
    match (cast, value) {
        (None, value) => value,
        (Some(PythonCast::Bool), ConfigValue::Known { value }) => ConfigValue::Known {
            value: Scalar::Boolean(match value {
                Scalar::String(value) => !value.is_empty(),
                Scalar::Integer(value) => value != 0,
                Scalar::Boolean(value) => value,
            }),
        },
        (Some(PythonCast::Bool), ConfigValue::Null {}) => ConfigValue::Known {
            value: Scalar::Boolean(false),
        },
        (
            Some(PythonCast::Int),
            ConfigValue::Known {
                value: Scalar::Integer(value),
            },
        ) => ConfigValue::Known {
            value: Scalar::Integer(value),
        },
        (
            Some(PythonCast::Int),
            ConfigValue::Known {
                value: Scalar::Boolean(value),
            },
        ) => ConfigValue::Known {
            value: Scalar::Integer(i64::from(value)),
        },
        (
            Some(PythonCast::Int),
            ConfigValue::Known {
                value: Scalar::String(value),
            },
        ) => parse_python_decimal(&value).map_or_else(unknown, |value| ConfigValue::Known {
            value: Scalar::Integer(value),
        }),
        (
            _,
            value @ (ConfigValue::Missing {}
            | ConfigValue::Unknown { .. }
            | ConfigValue::Redacted {}
            | ConfigValue::Conflict { .. }),
        ) => value,
        _ => unknown(),
    }
}

fn integer(port: u16) -> ConfigValue {
    ConfigValue::Known {
        value: Scalar::Integer(i64::from(port)),
    }
}
