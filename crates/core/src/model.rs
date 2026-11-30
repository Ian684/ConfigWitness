use crate::{RelativePath, SourceSpan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Scalar {
    String(String),
    Integer(i64),
    Boolean(bool),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnknownReason {
    Unsupported,
    Unavailable,
    Secret,
    Limit,
    Cycle,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConfigValue {
    Known { value: Scalar },
    Missing {},
    Null {},
    Unknown { reason: UnknownReason },
    Conflict { definitions: Vec<SourceSpan> },
    Redacted {},
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeKind {
    Project,
    HostInterpolation,
    Service,
    ContainerRuntime,
    Process,
    AppSettings,
    Function,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KeyId {
    pub scope: ScopeKind,
    pub owner: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Observed,
    Derived,
    Assumed,
    Heuristic,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub key: KeyId,
    pub value: ConfigValue,
    pub source: SourceSpan,
    pub precedence_rule: String,
    pub adapter_version: String,
    pub evidence: EvidenceKind,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum CirVersion {
    #[serde(rename = "confsequence-cir/1", alias = "configwitness-cir/1")]
    V1,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cir {
    pub schema_version: CirVersion,
    pub scenario_id: String,
    pub definitions: Vec<Definition>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ScenarioVersion {
    #[serde(rename = "confsequence-scenario/1", alias = "configwitness-scenario/1")]
    V1,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Linux,
    Macos,
    Windows,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretPolicy {
    Symbolic,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScanLimits {
    pub files: std::num::NonZeroU32,
    pub bytes_per_file: std::num::NonZeroU32,
    pub depth: std::num::NonZeroU32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub schema_version: ScenarioVersion,
    pub id: String,
    pub root: Option<RelativePath>,
    pub revision: Option<String>,
    pub platform: Platform,
    pub cwd: Option<RelativePath>,
    pub compose_files: Vec<RelativePath>,
    pub env_files: Vec<RelativePath>,
    pub profiles: Vec<String>,
    pub environment_ref: Option<RelativePath>,
    pub image_metadata_ref: Option<RelativePath>,
    pub entrypoint_mode: Option<String>,
    pub versions: BTreeMap<String, String>,
    pub assumptions: Vec<String>,
    pub limits: ScanLimits,
    pub secret_policy: SecretPolicy,
}
