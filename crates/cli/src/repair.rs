use crate::{CommandResult, json, load_rules, load_scenario, read_input};
use clap::Args;
use configwitness_core::{
    DomainBook, RelativePath, RepairError, RepairRequest, apply_repair, preview_repair,
};
use std::{io::Write, path::PathBuf};

#[derive(Args)]
pub(crate) struct RepairArgs {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    scenario: Option<PathBuf>,
    #[arg(long)]
    rules: PathBuf,
    #[arg(long)]
    domain: PathBuf,
    #[arg(long)]
    finding: String,
    #[arg(long = "allow", required = true)]
    allowed: Vec<String>,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=20))]
    max_candidates: u8,
    #[arg(long, requires = "candidate")]
    apply: bool,
    #[arg(long, requires = "apply")]
    candidate: Option<String>,
}

pub(crate) fn run(args: RepairArgs, output: &mut impl Write) -> CommandResult {
    let scenario = load_scenario(args.scenario.as_deref())?;
    let rules = load_rules(Some(&args.rules))?;
    let domain = DomainBook::parse_json(&read_input(&args.domain)?)
        .map_err(|_| "Invalid or unsupported repair domain.")?;
    let allowed = args
        .allowed
        .into_iter()
        .map(RelativePath::new)
        .collect::<Result<Vec<_>, _>>()?;
    let request = RepairRequest {
        rules: &rules,
        rule_id: &args.finding,
        domain: &domain,
        allowed: &allowed,
        max_candidates: usize::from(args.max_candidates),
    };
    if args.apply {
        let candidate = args
            .candidate
            .as_deref()
            .ok_or("An explicit preview candidate is required.")?;
        let result = apply_repair(&args.root, &scenario, request, candidate).map_err(message)?;
        json(output, &result)?;
    } else {
        let result = preview_repair(&args.root, &scenario, request).map_err(message)?;
        json(output, &result)?;
    }
    Ok(0)
}

fn message(error: RepairError) -> &'static str {
    match error {
        RepairError::Input => "Invalid repair input or a source that cannot be safely backed up.",
        RepairError::Analysis => "Cannot reanalyze the proposed edit.",
        RepairError::Cancelled => "Repair analysis cancelled.",
        RepairError::Stale => "The preview no longer matches the workspace.",
        RepairError::Write => "Cannot lock, back up, or atomically replace the selected file.",
    }
}
