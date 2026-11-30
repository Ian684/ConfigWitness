mod counterexamples;
mod mcp;
mod repair;
mod replay;
mod report;
mod scenario;
mod studio;
mod studio_http;

use clap::{Parser, Subcommand};
use configwitness_core::{
    Cir, DependencyEdge, DiagnosticStatus, GitDiffError, ImpactSlice, KeyId, Rule, RuleBook,
    Scenario, ScopeKind, Severity, SliceDirection, WorkspaceScan, diff_git_with_rules,
    sarif_report, scan_workspace,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(version, about = "Local configuration analysis")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Report the installed build version and platform.
    Doctor,
    /// Print the embedded synthetic CIR fixture.
    Demo {
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
    },
    /// Scan a working tree without executing project code.
    Scan {
        #[arg(default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        scenario: Option<PathBuf>,
        #[arg(long)]
        rules: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = ScanFormat::Text)]
        format: ScanFormat,
        #[arg(long)]
        strict: bool,
        #[arg(long, value_enum, default_value_t = FailOn::Error)]
        fail_on: FailOn,
    },
    /// Explain a key's value, sources, and upstream bindings.
    Explain {
        key: String,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        scenario: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
    },
    /// Export the dependency graph and optional forward impact slices.
    Graph {
        #[arg(long)]
        root: Option<String>,
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long)]
        scenario: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = GraphFormat::Json)]
        format: GraphFormat,
    },
    /// Compare configuration from two committed Git revisions.
    Diff {
        base: String,
        head: String,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        scenario: Option<PathBuf>,
        #[arg(long)]
        rules: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = DiffFormat::Json)]
        format: DiffFormat,
        #[arg(long)]
        strict: bool,
        #[arg(long, value_enum, default_value_t = FailOn::Error)]
        fail_on: FailOn,
    },
    /// Search an explicit finite domain for independently verified counterexamples.
    Counterexamples(counterexamples::CounterexampleArgs),
    /// Preview verified sample configuration repairs or apply an explicit candidate.
    Repair(repair::RepairArgs),
    /// Replay a verified built-in witness in an explicitly enabled isolation runtime.
    Replay(replay::ReplayArgs),
    /// Describe observed and unknown coverage for a selected workspace.
    Coverage(report::CoverageArgs),
    /// Export a redacted local report as JSON, standalone HTML, or Markdown.
    Report(report::ReportArgs),
    /// Convert a Studio draft into a complete scenario JSON document.
    Scenario(scenario::ScenarioArgs),
    /// Serve the local browser Studio on a loopback address.
    Studio(studio::StudioArgs),
    /// Serve allowlisted read-only analysis tools over MCP stdio.
    Mcp(mcp::McpArgs),
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ScanFormat {
    Text,
    Json,
    Sarif,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum GraphFormat {
    Json,
    Dot,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum DiffFormat {
    Json,
    Sarif,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FailOn {
    Never,
    Note,
    Warning,
    Error,
}

impl FailOn {
    fn matches(self, finding: &configwitness_core::Finding) -> bool {
        if !matches!(
            finding.status,
            DiagnosticStatus::ProvenInModel | DiagnosticStatus::RuntimeConfirmed
        ) {
            return false;
        }
        match self {
            Self::Never => false,
            Self::Note => true,
            Self::Warning => finding.severity != Severity::Note,
            Self::Error => finding.severity == Severity::Error,
        }
    }
}

fn dot(
    output: &mut impl Write,
    all_keys: &BTreeSet<&KeyId>,
    all_edges: &[DependencyEdge],
    slices: Option<&[ImpactSlice]>,
) -> io::Result<()> {
    let (keys, edges): (BTreeSet<&KeyId>, Vec<&DependencyEdge>) = match slices {
        Some(slices) => (
            slices
                .iter()
                .flat_map(|slice| {
                    std::iter::once(&slice.root).chain(slice.nodes.iter().map(|node| &node.key))
                })
                .collect(),
            slices
                .iter()
                .flat_map(|slice| slice.nodes.iter().map(|node| &node.via))
                .collect(),
        ),
        None => (all_keys.clone(), all_edges.iter().collect()),
    };
    let ids: BTreeMap<_, _> = keys
        .into_iter()
        .enumerate()
        .map(|(id, key)| (key, id))
        .collect();
    writeln!(output, "digraph configuration {{")?;
    for (key, id) in &ids {
        let label = format!("{}:{} {}", scope_name(key.scope), key.owner, key.name);
        let escaped = label
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r");
        writeln!(output, "  n{id} [label=\"{escaped}\"];")?;
    }
    for edge in edges {
        writeln!(
            output,
            "  n{} -> n{} [label=\"{:?}\"];",
            ids[&edge.from], ids[&edge.to], edge.kind
        )?;
    }
    writeln!(output, "}}")
}

type CommandResult = Result<u8, &'static str>;

fn load_scenario(scenario: Option<&Path>) -> Result<Scenario, &'static str> {
    Ok(match scenario {
        Some(path) => serde_json::from_slice::<Scenario>(&read_input(path)?)
            .map_err(|_| "Invalid scenario format or version.")?,
        None => Scenario::working_tree(),
    })
}

fn load_rules(path: Option<&Path>) -> Result<Vec<Rule>, &'static str> {
    path.map(|path| {
        RuleBook::parse_json(&read_input(path)?)
            .map(|book| book.rules)
            .map_err(|_| "Invalid rules format, types, or resource limits.")
    })
    .transpose()
    .map(Option::unwrap_or_default)
}

fn read_input(path: &Path) -> Result<Vec<u8>, &'static str> {
    configwitness_core::read_control_file(path, 128 * 1024)
        .map(String::into_bytes)
        .map_err(|kind| match kind {
            configwitness_core::WorkspaceIssueKind::Limit => "The selected file exceeds 128 KiB.",
            _ => "Cannot read the selected ordinary UTF-8 file.",
        })
}

fn inspect(root: &Path, scenario: Option<&Path>) -> Result<WorkspaceScan, &'static str> {
    let scenario = load_scenario(scenario)?;
    scan_workspace(root, &scenario).map_err(|error| match error {
        configwitness_core::WorkspaceError::RootUnavailable => {
            "Cannot open the selected workspace."
        }
        configwitness_core::WorkspaceError::UnsupportedScenario => {
            "Unsupported working-tree scenario."
        }
        configwitness_core::WorkspaceError::AnalysisLimit => {
            "The analysis exceeded a resource limit."
        }
        configwitness_core::WorkspaceError::Cancelled => "Analysis cancelled.",
    })
}

fn json(output: &mut impl Write, value: &impl Serialize) -> Result<(), &'static str> {
    serde_json::to_writer_pretty(&mut *output, value).map_err(|_| "Cannot write JSON output.")?;
    writeln!(output).map_err(|_| "Cannot write output.")
}

fn explain(
    output: &mut impl Write,
    report: &WorkspaceScan,
    name: &str,
    scope: Option<&str>,
    format: OutputFormat,
) -> CommandResult {
    let graph = report
        .dependency_graph()
        .map_err(|_| "Cannot build the dependency graph.")?;
    #[derive(Serialize)]
    struct Explanation<'a> {
        key: &'a KeyId,
        value: &'a configwitness_core::ConfigValue,
        candidates: &'a [configwitness_core::ResolutionCandidate],
        upstream: Vec<DependencyEdge>,
    }
    let mut matches = Vec::new();
    for entry in report
        .values
        .iter()
        .filter(|entry| entry.key.name == name && scope_matches(&entry.key, scope))
    {
        let slice = graph
            .slice(&entry.key, SliceDirection::Backward)
            .map_err(|_| "Cannot find the scoped key.")?;
        let upstream = slice.nodes.into_iter().map(|node| node.via).collect();
        matches.push(Explanation {
            key: &entry.key,
            value: &entry.value,
            candidates: &entry.candidates,
            upstream,
        });
    }
    match format {
        OutputFormat::Json => json(
            output,
            &serde_json::json!({
                "schema_version": "configwitness-explain/1", "analysis_id": report.analysis_id,
                "scenario_id": report.scenario_id, "matches": matches,
            }),
        )?,
        OutputFormat::Text if matches.is_empty() => {
            writeln!(output, "No matching configuration definitions.")
                .map_err(|_| "Cannot write output.")?;
        }
        OutputFormat::Text => {
            for matched in matches {
                writeln!(
                    output,
                    "{} = {}",
                    configwitness_core::key_label(matched.key),
                    configwitness_core::value_label(matched.value)
                )
                .map_err(|_| "Cannot write output.")?;
                for candidate in matched.candidates {
                    let source = &candidate.definition.source;
                    let (line, column) = source.line_column();
                    writeln!(
                        output,
                        "  {} {}:{line}:{column} ({}, {})",
                        configwitness_core::wire_name(&candidate.status),
                        source.path,
                        candidate.definition.precedence_rule,
                        candidate.definition.adapter_version
                    )
                    .map_err(|_| "Cannot write output.")?;
                }
                for edge in matched.upstream {
                    let (line, column) = edge.source.line_column();
                    writeln!(
                        output,
                        "  {} {} at {}:{line}:{column}",
                        configwitness_core::wire_name(&edge.kind),
                        configwitness_core::key_label(&edge.from),
                        edge.source.path
                    )
                    .map_err(|_| "Cannot write output.")?;
                }
            }
        }
    }
    Ok(0)
}

fn scope_matches(key: &KeyId, scope: Option<&str>) -> bool {
    scope.is_none_or(|scope| {
        scope.split_once(':').map_or_else(
            || scope == scope_name(key.scope),
            |(kind, owner)| kind == scope_name(key.scope) && owner == key.owner,
        )
    })
}

fn scope_name(scope: ScopeKind) -> &'static str {
    configwitness_core::scope_label(scope)
}

fn run(command: Command, output: &mut impl Write) -> CommandResult {
    match command {
        Command::Counterexamples(args) => return counterexamples::run(args, output),
        Command::Repair(args) => return repair::run(args, output),
        Command::Replay(args) => return replay::run(args, output),
        Command::Coverage(args) => return report::coverage_command(args, output),
        Command::Report(args) => return report::report_command(args, output),
        Command::Scenario(args) => return scenario::run(args, output),
        Command::Studio(args) => return studio::run(args, output),
        Command::Mcp(args) => return mcp::run(args, output),
        Command::Doctor => {
            writeln!(
                output,
                "ConfigWitness {} ({}-{})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::ARCH,
                std::env::consts::OS
            )
            .map_err(|_| "Cannot write output.")?;
        }
        Command::Demo { format } => {
            let cir: Cir = serde_json::from_str(include_str!("../../../fixtures/demo/cir.json"))
                .map_err(|_| "Cannot load the embedded CIR fixture.")?;
            match format {
                OutputFormat::Text => writeln!(
                    output,
                    "DEMO — embedded synthetic CIR fixture ({} definitions).",
                    cir.definitions.len()
                )
                .map_err(|_| "Cannot write output.")?,
                OutputFormat::Json => json(output, &cir)?,
            }
        }
        Command::Scan {
            root,
            scenario,
            rules,
            format,
            strict,
            fail_on,
        } => {
            let mut report = inspect(&root, scenario.as_deref())?;
            let rules = load_rules(rules.as_deref())?;
            if !rules.is_empty() {
                report
                    .add_rules(&rules)
                    .map_err(|_| "Cannot evaluate the selected rules.")?;
            }
            match format {
                ScanFormat::Json => json(output, &report)?,
                ScanFormat::Sarif => json(
                    output,
                    &sarif_report(
                        report.findings.iter().map(|finding| (finding, None)),
                        &report.issues,
                    ),
                )?,
                ScanFormat::Text => {
                    writeln!(
                        output,
                        "{} files, {} scoped keys, {} coverage issue{}.",
                        report.files.len(),
                        report.values.len(),
                        report.issues.len(),
                        if report.issues.len() == 1 { "" } else { "s" }
                    )
                    .map_err(|_| "Cannot write output.")?;
                    if let Some(example) = &report.example_environment {
                        writeln!(output, "Host interpolation assumes {example}.")
                            .map_err(|_| "Cannot write output.")?;
                    }
                    for finding in &report.findings {
                        let keys = finding
                            .keys
                            .iter()
                            .map(configwitness_core::key_label)
                            .collect::<Vec<_>>()
                            .join(", ");
                        let sources = finding
                            .sources
                            .iter()
                            .map(|source| format!("{}:{}", source.path, source.line_column().0))
                            .collect::<Vec<_>>()
                            .join(", ");
                        writeln!(
                            output,
                            "{:?} {} · {} · {keys} · {sources}",
                            finding.rule,
                            configwitness_core::wire_name(&finding.status),
                            finding.rule.title()
                        )
                        .map_err(|_| "Cannot write output.")?;
                    }
                    for issue in &report.issues {
                        writeln!(
                            output,
                            "Coverage issue: {} {}",
                            configwitness_core::wire_name(&issue.kind),
                            issue.path.as_ref().map_or("", |path| path.as_str())
                        )
                        .map_err(|_| "Cannot write output.")?;
                    }
                }
            }
            return Ok(
                if report
                    .findings
                    .iter()
                    .any(|finding| fail_on.matches(finding))
                {
                    1
                } else if strict && !report.issues.is_empty() {
                    3
                } else {
                    0
                },
            );
        }
        Command::Explain {
            key,
            scope,
            root,
            scenario,
            format,
        } => {
            let report = inspect(&root, scenario.as_deref())?;
            return explain(output, &report, &key, scope.as_deref(), format);
        }
        Command::Graph {
            root,
            workspace,
            scenario,
            format,
        } => {
            let report = inspect(&workspace, scenario.as_deref())?;
            let graph = report
                .dependency_graph()
                .map_err(|_| "Cannot build the dependency graph.")?;
            let keys: BTreeSet<_> = report
                .values
                .iter()
                .map(|value| &value.key)
                .chain(
                    report
                        .dependencies
                        .iter()
                        .flat_map(|edge| [&edge.from, &edge.to]),
                )
                .collect();
            let slices = root
                .map(|name| {
                    keys.iter()
                        .filter(|key| key.name == name)
                        .map(|key| graph.slice(key, SliceDirection::Forward))
                        .collect::<Result<Vec<_>, _>>()
                })
                .transpose()
                .map_err(|_| "Cannot resolve an impact slice.")?;
            match format {
                GraphFormat::Json => json(
                    output,
                    &serde_json::json!({
                        "schema_version": "configwitness-graph/1", "analysis_id": report.analysis_id,
                        "nodes": keys, "edges": report.dependencies, "cycles": graph.cycles(), "slices": slices,
                    }),
                )?,
                GraphFormat::Dot => dot(output, &keys, &report.dependencies, slices.as_deref())
                    .map_err(|_| "Cannot write output.")?,
            }
        }
        Command::Diff {
            base,
            head,
            root,
            scenario,
            rules,
            format,
            strict,
            fail_on,
        } => {
            let scenario = load_scenario(scenario.as_deref())?;
            let rules = load_rules(rules.as_deref())?;
            let report =
                diff_git_with_rules(&root, &base, &head, &scenario, &rules).map_err(|error| {
                    match error {
                        GitDiffError::Repository => "Cannot open the selected Git repository root.",
                        GitDiffError::Revision => "Cannot resolve a selected Git commit.",
                        GitDiffError::Object => "Cannot read local Git objects.",
                        GitDiffError::Limit => "Git input exceeded a resource limit.",
                        GitDiffError::Scenario => "Unsupported Git comparison scenario.",
                        GitDiffError::Analysis => "Cannot analyze the Git snapshots.",
                        GitDiffError::Cancelled => "Git comparison cancelled.",
                    }
                })?;
            match format {
                DiffFormat::Json => json(output, &report)?,
                DiffFormat::Sarif => json(
                    output,
                    &sarif_report(
                        report.findings.iter().filter_map(|change| {
                            change
                                .head
                                .as_ref()
                                .map(|finding| (finding, Some(change.transition)))
                        }),
                        &report.head_issues,
                    ),
                )?,
            }
            return Ok(
                if report
                    .findings
                    .iter()
                    .filter_map(|change| change.head.as_ref())
                    .any(|finding| fail_on.matches(finding))
                {
                    1
                } else if strict
                    && (!report.head_issues.is_empty()
                        || report.unsupported_syntax_paths != 0
                        || report.impact_truncated)
                {
                    3
                } else {
                    0
                },
            );
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    let args = Cli::parse();
    let mut output = io::BufWriter::new(io::stdout().lock());
    match run(args.command, &mut output).and_then(|code| {
        output.flush().map_err(|_| "Cannot flush output.")?;
        Ok(code)
    }) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
