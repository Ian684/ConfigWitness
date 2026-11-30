use crate::junit::{self, JunitSummary};
use crate::{
    ConfigValue, DiagnosticStatus, Finding, KeyId, RuleCode, Scalar, Severity, SourceSpan,
    WorkspaceScan,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoverageEvidence {
    schema_version: CoverageVersion,
    scenario_id: String,
    pub expected: Vec<String>,
    pub observations: Option<Vec<Observation>>,
    pub complete: bool,
}

#[derive(Debug, Deserialize)]
enum CoverageVersion {
    #[serde(
        rename = "confsequence-coverage-evidence/1",
        alias = "configwitness-coverage-evidence/1"
    )]
    V1,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub id: String,
    pub outcome: ObservationOutcome,
    pub source: Option<SourceSpan>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ObservationOutcome {
    Passed,
    Failed,
    Skipped,
    /// A runner record that cannot establish whether the test executed.
    #[serde(skip_deserializing)]
    Unknown,
}

#[derive(Debug, Serialize)]
pub struct CoverageCheck {
    pub expected_combinations: usize,
    pub executed_combinations: Option<usize>,
    pub complete: bool,
    pub findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub junit: Option<JunitSummary>,
}

impl CoverageEvidence {
    pub fn parse_json(bytes: &[u8]) -> Result<Self, &'static str> {
        Self::parse(bytes, false)
    }

    /// Parse a plan whose observations come from a JUnit report.
    ///
    /// The plan supplies the expected identifiers and states whether the report
    /// covers the complete run. Inline observations are not allowed.
    pub fn parse_junit_plan(
        plan: &[u8],
        report: &str,
        report_path: &str,
    ) -> Result<(Self, JunitSummary), &'static str> {
        let mut evidence = Self::parse(plan, true)?;
        if evidence.observations.is_some() {
            return Err("Use either inline observations or a JUnit report.");
        }
        let read = junit::read(report, report_path, valid_id)?;
        if read.summary.unmapped > 0 {
            evidence.complete = false;
        }
        evidence.observations = Some(read.observations);
        Ok((evidence, read.summary))
    }

    fn parse(bytes: &[u8], junit: bool) -> Result<Self, &'static str> {
        if bytes.len() > 128 * 1024 {
            return Err("Coverage evidence exceeds the input limit.");
        }
        let evidence: Self =
            serde_json::from_slice(bytes).map_err(|_| "Invalid coverage evidence.")?;
        let CoverageVersion::V1 = evidence.schema_version;
        let count = evidence.observations.as_ref().map_or(0, Vec::len);
        if !valid_id(&evidence.scenario_id)
            || evidence.expected.len() > 1024
            || count > 1024
            || evidence.expected.iter().any(|id| !valid_id(id))
            || evidence.expected.iter().collect::<BTreeSet<_>>().len() != evidence.expected.len()
            || evidence.observations.as_ref().is_some_and(|items| {
                items.iter().any(|item| !valid_id(&item.id))
                    || items
                        .iter()
                        .map(|item| &item.id)
                        .collect::<BTreeSet<_>>()
                        .len()
                        != items.len()
            })
            || (evidence.complete && evidence.observations.is_none() && !junit)
        {
            return Err("Invalid coverage case identifiers or completeness.");
        }
        Ok(evidence)
    }

    pub fn evaluate(&self, scan: &WorkspaceScan) -> Result<CoverageCheck, &'static str> {
        if scan.scenario_id != self.scenario_id {
            return Err("Coverage evidence is for a different scenario.");
        }
        let mut findings = Vec::new();
        let executed = self.observations.as_ref().map(|items| {
            items
                .iter()
                .filter(|item| {
                    matches!(
                        item.outcome,
                        ObservationOutcome::Passed | ObservationOutcome::Failed
                    )
                })
                .map(|item| &item.id)
                .collect::<BTreeSet<_>>()
        });
        let measured = executed
            .as_ref()
            .map(|items| self.expected.iter().filter(|id| items.contains(id)).count());
        for id in &self.expected {
            if executed.as_ref().is_some_and(|items| items.contains(id)) {
                continue;
            }
            let observed = self
                .observations
                .as_ref()
                .and_then(|items| items.iter().find(|item| item.id == *id));
            let unknown = observed.is_some_and(|item| item.outcome == ObservationOutcome::Unknown);
            let sources = observed
                .and_then(|item| item.source.clone())
                .into_iter()
                .collect();
            findings.push(Finding::new(
                RuleCode::CW010,
                id,
                if self.complete && !unknown {
                    DiagnosticStatus::ProvenInModel
                } else {
                    DiagnosticStatus::Inconclusive
                },
                Severity::Warning,
                Vec::new(),
                sources,
            ));
        }
        Ok(CoverageCheck {
            expected_combinations: self.expected.len(),
            executed_combinations: measured,
            complete: self.complete,
            findings,
            junit: None,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriftPolicy {
    schema_version: DriftVersion,
    base_scenario: String,
    head_scenario: String,
    pairs: Vec<DriftPair>,
}

#[derive(Debug, Deserialize)]
enum DriftVersion {
    #[serde(
        rename = "confsequence-drift-policy/1",
        alias = "configwitness-drift-policy/1"
    )]
    V1,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DriftPair {
    id: String,
    base: KeyId,
    head: KeyId,
    #[serde(default)]
    allowed: Vec<Allowance>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Allowance {
    base: Scalar,
    head: Scalar,
}

#[derive(Debug, Serialize)]
pub struct ScenarioComparison {
    pub base_scenario: String,
    pub head_scenario: String,
    pub declared_pairs: usize,
    pub findings: Vec<Finding>,
}

impl DriftPolicy {
    /// Return the scenario identifiers required for both sides of the comparison.
    pub fn scenario_ids(&self) -> (&str, &str) {
        (&self.base_scenario, &self.head_scenario)
    }

    pub fn parse_json(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > 128 * 1024 {
            return Err("Drift policy exceeds the input limit.");
        }
        let policy: Self = serde_json::from_slice(bytes).map_err(|_| "Invalid drift policy.")?;
        let DriftVersion::V1 = policy.schema_version;
        if !valid_id(&policy.base_scenario)
            || !valid_id(&policy.head_scenario)
            || policy.base_scenario == policy.head_scenario
            || policy.pairs.len() > 256
            || policy
                .pairs
                .iter()
                .any(|pair| !valid_id(&pair.id) || pair.allowed.len() > 32)
            || policy
                .pairs
                .iter()
                .map(|pair| &pair.id)
                .collect::<BTreeSet<_>>()
                .len()
                != policy.pairs.len()
        {
            return Err("Invalid drift pairs or scenario identifiers.");
        }
        for pair in &policy.pairs {
            crate::rules::validate_key(&pair.base).map_err(|_| "Invalid base key.")?;
            crate::rules::validate_key(&pair.head).map_err(|_| "Invalid head key.")?;
            for allowance in &pair.allowed {
                crate::rules::validate_scalar(&allowance.base)
                    .map_err(|_| "Invalid allowed value.")?;
                crate::rules::validate_scalar(&allowance.head)
                    .map_err(|_| "Invalid allowed value.")?;
            }
        }
        Ok(policy)
    }

    pub fn evaluate(
        &self,
        base: &WorkspaceScan,
        head: &WorkspaceScan,
    ) -> Result<ScenarioComparison, &'static str> {
        if base.scenario_id != self.base_scenario || head.scenario_id != self.head_scenario {
            return Err("Drift policy names different scenarios.");
        }
        let mut findings = Vec::new();
        for pair in &self.pairs {
            let left = base.values.iter().find(|value| value.key == pair.base);
            let right = head.values.iter().find(|value| value.key == pair.head);
            let status = match (
                left.map(|value| &value.value),
                right.map(|value| &value.value),
            ) {
                (Some(a), Some(b)) if comparable(a) && comparable(b) => {
                    if a == b
                        || matches!((a,b),(ConfigValue::Known{value:a},ConfigValue::Known{value:b})
                        if pair.allowed.iter().any(|allowance|allowance.base==*a && allowance.head==*b))
                    {
                        continue;
                    }
                    DiagnosticStatus::ProvenInModel
                }
                _ => DiagnosticStatus::Inconclusive,
            };
            let sources = left
                .into_iter()
                .chain(right)
                .flat_map(|resolution| resolution.candidates.first())
                .map(|candidate| candidate.definition.source.clone())
                .collect();
            findings.push(Finding::new(
                RuleCode::CW008,
                &pair.id,
                status,
                Severity::Warning,
                vec![pair.base.clone(), pair.head.clone()],
                sources,
            ));
        }
        Ok(ScenarioComparison {
            base_scenario: self.base_scenario.clone(),
            head_scenario: self.head_scenario.clone(),
            declared_pairs: self.pairs.len(),
            findings,
        })
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn comparable(value: &ConfigValue) -> bool {
    matches!(
        value,
        ConfigValue::Known { .. } | ConfigValue::Missing {} | ConfigValue::Null {}
    )
}
