use crate::{CommandResult, json, load_scenario, read_input};
use clap::Args;
use confsequence_core::{RelativePath, Scenario, validate_scenario};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::PathBuf};

#[derive(Args)]
pub(crate) struct ScenarioArgs {
    /// Versioned scenario draft exported from Studio.
    #[arg(long)]
    draft: PathBuf,
    /// Base scenario providing the workspace options outside the draft.
    #[arg(long)]
    base: Option<PathBuf>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScenarioDraft {
    pub(crate) id: String,
    profiles: Vec<String>,
    compose_files: Vec<RelativePath>,
    env_files: Vec<RelativePath>,
    environment_ref: Option<RelativePath>,
    image_metadata_ref: Option<RelativePath>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScenarioDraftDocument {
    schema_version: ScenarioDraftVersion,
    pub(crate) draft: ScenarioDraft,
}

#[derive(Deserialize, Serialize)]
enum ScenarioDraftVersion {
    #[serde(
        rename = "confsequence-scenario-draft/1",
        alias = "configwitness-scenario-draft/1"
    )]
    V1,
}

impl ScenarioDraft {
    pub(crate) fn from_base(base: &Scenario) -> Self {
        Self {
            id: base.id.clone(),
            profiles: base.profiles.clone(),
            compose_files: base.compose_files.clone(),
            env_files: base.env_files.clone(),
            environment_ref: base.environment_ref.clone(),
            image_metadata_ref: base.image_metadata_ref.clone(),
        }
    }

    pub(crate) fn into_scenario(self, base: &Scenario) -> Result<Scenario, &'static str> {
        if !valid_profiles(&self.profiles) {
            return Err("Invalid scenario draft profiles.");
        }
        let scenario = Scenario {
            id: self.id,
            profiles: self.profiles,
            compose_files: self.compose_files,
            env_files: self.env_files,
            environment_ref: self.environment_ref,
            image_metadata_ref: self.image_metadata_ref,
            ..base.clone()
        };
        validate_scenario(&scenario).map_err(|_| "Invalid scenario draft selectors.")?;
        Ok(scenario)
    }
}

pub(crate) fn valid_profiles(profiles: &[String]) -> bool {
    profiles.len() <= 24
        && profiles.iter().all(|profile| {
            !profile.is_empty()
                && profile.len() <= 64
                && profile.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'*')
                })
        })
}

pub(crate) fn run(args: ScenarioArgs, output: &mut impl Write) -> CommandResult {
    let base = load_scenario(args.base.as_deref())?;
    let document: ScenarioDraftDocument = serde_json::from_slice(&read_input(&args.draft)?)
        .map_err(|_| "Invalid scenario draft format or version.")?;
    json(output, &document.draft.into_scenario(&base)?)?;
    Ok(0)
}
