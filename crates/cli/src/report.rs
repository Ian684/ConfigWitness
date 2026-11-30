use crate::{CommandResult, inspect, json, load_rules, read_input};
use clap::{Args, ValueEnum};
use configwitness_core::{AnalysisReport, CoverageEvidence, DriftPolicy, WorkspaceScan, coverage};
use std::{
    fs::OpenOptions,
    io::{BufWriter, Write},
    path::PathBuf,
};

#[derive(Args)]
pub(crate) struct CoverageArgs {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    scenario: Option<PathBuf>,
    #[arg(long)]
    observations: Option<PathBuf>,
    /// JUnit XML report whose test cases supply the observations for the plan.
    #[arg(long, requires = "observations")]
    junit: Option<PathBuf>,
    #[arg(long, requires = "drift_policy")]
    compare_scenario: Option<PathBuf>,
    #[arg(long, requires = "compare_scenario")]
    drift_policy: Option<PathBuf>,
}

#[derive(Args)]
pub(crate) struct ReportArgs {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    scenario: Option<PathBuf>,
    #[arg(long)]
    rules: Option<PathBuf>,
    #[arg(long, value_enum, default_value_t = Format::Json)]
    format: Format,
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Html,
    Markdown,
}

pub(crate) fn coverage_command(args: CoverageArgs, output: &mut impl Write) -> CommandResult {
    let scan = inspect(&args.root, args.scenario.as_deref())?;
    let mut result =
        serde_json::to_value(coverage(&scan)).map_err(|_| "Cannot encode coverage.")?;
    if let Some(path) = args.observations {
        let plan = read_input(&path)?;
        let check = match args.junit {
            Some(report) => {
                let label = junit_label(&report);
                let text = String::from_utf8(read_input(&report)?)
                    .map_err(|_| "Cannot read the selected ordinary UTF-8 file.")?;
                let (evidence, summary) = CoverageEvidence::parse_junit_plan(&plan, &text, &label)?;
                let mut check = evidence.evaluate(&scan)?;
                check.junit = Some(summary);
                check
            }
            None => CoverageEvidence::parse_json(&plan)?.evaluate(&scan)?,
        };
        result["observed_test_coverage"] = serde_json::json!(check.executed_combinations);
        result["observations"] =
            serde_json::to_value(check).map_err(|_| "Cannot encode coverage evidence.")?;
    }
    if let (Some(scenario), Some(policy)) = (args.compare_scenario, args.drift_policy) {
        let compared = inspect(&args.root, Some(&scenario))?;
        let change = DriftPolicy::parse_json(&read_input(&policy)?)?.evaluate(&scan, &compared)?;
        result["scenario_comparison"] =
            serde_json::to_value(change).map_err(|_| "Cannot encode scenario comparison.")?;
    }
    json(output, &result)?;
    Ok(0)
}

/// Name report spans with the given relative path, or only the file name.
fn junit_label(path: &std::path::Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let portable = path.is_relative()
        && !text
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if portable {
        text
    } else {
        path.file_name().map_or_else(
            || "junit.xml".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

pub(crate) fn report_command(args: ReportArgs, output: &mut impl Write) -> CommandResult {
    let mut scan: WorkspaceScan = inspect(&args.root, args.scenario.as_deref())?;
    let rules = load_rules(args.rules.as_deref())?;
    if !rules.is_empty() {
        scan.add_rules(&rules)
            .map_err(|_| "Cannot evaluate the selected rules.")?;
    }
    let report = AnalysisReport::new(&scan);
    let emit = |output: &mut dyn Write| -> Result<(), &'static str> {
        match args.format {
            Format::Json => {
                serde_json::to_writer_pretty(&mut *output, &report)
                    .map_err(|_| "Cannot write report.")?;
                writeln!(output).map_err(|_| "Cannot write report.")
            }
            Format::Html => output
                .write_all(report.html().as_bytes())
                .map_err(|_| "Cannot write report."),
            Format::Markdown => output
                .write_all(report.markdown().as_bytes())
                .map_err(|_| "Cannot write report."),
        }
    };
    if let Some(path) = args.out {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|_| "Cannot create the selected report file.")?;
        let mut file = BufWriter::new(file);
        emit(&mut file)?;
        file.flush().map_err(|_| "Cannot flush the report file.")?;
    } else {
        emit(output)?;
    }
    Ok(0)
}
