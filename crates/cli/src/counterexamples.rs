use crate::{CommandResult, inspect, json, read_input};
use clap::{Args, ValueEnum};
use confsequence_core::{
    DomainBook, RuleBook, SearchBudget, SearchStrategy, find_counterexamples_with_strategy,
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Args)]
pub(crate) struct CounterexampleArgs {
    #[arg(long)]
    root: Option<PathBuf>,
    #[arg(long, requires = "root")]
    scenario: Option<PathBuf>,
    #[arg(long, requires = "domain")]
    rules: Option<PathBuf>,
    #[arg(long, requires = "rules")]
    domain: Option<PathBuf>,
    #[arg(long)]
    rule: Option<String>,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=20))]
    max_results: u8,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u64).range(1..=600))]
    timeout: u64,
    #[arg(long, default_value_t = 100_000, value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
    max_nodes: u32,
    #[arg(long, value_enum, default_value_t = Mode::Sliced)]
    strategy: Mode,
}

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Full,
    Sliced,
}

#[derive(Serialize)]
struct WitnessReport {
    schema_version: &'static str,
    scenario_id: Option<String>,
    analysis_id: Option<String>,
    synthetic: bool,
    queries: Vec<confsequence_core::SearchReport>,
}

pub(crate) fn run(args: CounterexampleArgs, output: &mut impl Write) -> CommandResult {
    let (rules, domain, synthetic) = match (&args.rules, &args.domain) {
        (Some(rules), Some(domain)) => (read_input(rules)?, read_input(domain)?, false),
        (None, None) if args.root.is_none() => (
            include_bytes!("../embedded/fixtures/demo/witness.rules.json").to_vec(),
            include_bytes!("../embedded/fixtures/demo/witness.domain.json").to_vec(),
            true,
        ),
        _ => return Err("Workspace search requires an explicit rule file and finite domain."),
    };
    let mut rules = RuleBook::parse_json(&rules)
        .map_err(|_| "Invalid rules format, types, or resource limits.")?
        .rules;
    if let Some(name) = &args.rule {
        rules.retain(|rule| &rule.id == name);
    }
    if rules.is_empty() {
        return Err("No matching rules in the selected input.");
    }
    let domain =
        DomainBook::parse_json(&domain).map_err(|_| "Invalid or unsupported finite domain.")?;
    let mut baseline = BTreeMap::new();
    let mut scenario_id = None;
    let mut analysis_id = None;
    if synthetic {
        scenario_id = Some("synthetic-cache".to_owned());
    }
    if let Some(root) = &args.root {
        let report = inspect(root, args.scenario.as_deref())?;
        scenario_id = Some(report.scenario_id);
        analysis_id = Some(report.analysis_id);
        baseline.extend(
            report
                .values
                .into_iter()
                .map(|value| (value.key, value.value)),
        );
    }
    let strategy = match args.strategy {
        Mode::Full => SearchStrategy::Full,
        Mode::Sliced => SearchStrategy::Sliced,
    };
    let started = Instant::now();
    let duration = Duration::from_secs(args.timeout);
    let mut max_nodes = args.max_nodes as usize;
    let queries = rules
        .iter()
        .map(|rule| {
            let timeout = if max_nodes == 0 {
                Duration::ZERO
            } else {
                duration.saturating_sub(started.elapsed())
            };
            let result = find_counterexamples_with_strategy(
                rule,
                &domain,
                &baseline,
                SearchBudget {
                    max_results: usize::from(args.max_results),
                    max_nodes: max_nodes.max(1),
                    timeout,
                },
                strategy,
            );
            max_nodes = max_nodes.saturating_sub(result.visited_nodes);
            result
        })
        .collect();
    json(
        output,
        &WitnessReport {
            schema_version: "confsequence-witness/1",
            scenario_id,
            analysis_id,
            synthetic,
            queries,
        },
    )?;
    Ok(0)
}
