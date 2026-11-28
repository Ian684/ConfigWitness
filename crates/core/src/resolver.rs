use crate::dotenv::looks_sensitive;
use crate::{ConfigValue, Definition, KeyId, ScopeKind, UnknownReason};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Adapter-declared priorities grouped by scope. Larger priorities win.
pub type PrecedenceRules = BTreeMap<ScopeKind, BTreeMap<String, u16>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateStatus {
    Selected,
    Overridden,
    Contending,
    Inactive,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolutionCandidate {
    pub definition: Definition,
    pub status: CandidateStatus,
}

#[derive(Clone, Debug, Serialize)]
pub struct Resolution {
    pub key: KeyId,
    pub value: ConfigValue,
    pub candidates: Vec<ResolutionCandidate>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResolverError {
    Limit,
}

/// Select effective values for each fully scoped key and retain candidate evidence.
pub fn resolve_definitions(
    definitions: &[Definition],
    precedence: &PrecedenceRules,
    sensitive: &BTreeSet<KeyId>,
) -> Result<Vec<Resolution>, ResolverError> {
    if definitions.len() > 65536 {
        return Err(ResolverError::Limit);
    }
    let mut groups = BTreeMap::<&KeyId, Vec<Definition>>::new();
    for definition in definitions {
        groups
            .entry(&definition.key)
            .or_default()
            .push(definition.clone());
    }
    Ok(groups
        .into_iter()
        .map(|(key, definitions)| {
            resolve_group(
                key,
                definitions,
                precedence.get(&key.scope),
                sensitive.contains(key),
            )
        })
        .collect())
}

pub(crate) fn resolve_group(
    key: &KeyId,
    mut definitions: Vec<Definition>,
    rules: Option<&BTreeMap<String, u16>>,
    explicit_secret: bool,
) -> Resolution {
    let secret = explicit_secret
        || looks_sensitive(&key.name)
        || definitions
            .iter()
            .any(|definition| matches!(definition.value, ConfigValue::Redacted {}));
    let priority = |definition: &Definition| {
        rules
            .and_then(|rules| rules.get(&definition.precedence_rule))
            .copied()
    };
    if secret {
        for definition in &mut definitions {
            if matches!(definition.value, ConfigValue::Known { .. }) {
                definition.value = ConfigValue::Redacted {};
            }
        }
    }
    definitions.sort_by(|left, right| {
        priority(right)
            .cmp(&priority(left))
            .then_with(|| left.source.path.cmp(&right.source.path))
            .then_with(|| left.source.bytes().start.cmp(&right.source.bytes().start))
            .then_with(|| left.source.bytes().end.cmp(&right.source.bytes().end))
            .then_with(|| left.precedence_rule.cmp(&right.precedence_rule))
    });
    let no_order = definitions.len() > 1
        && definitions
            .iter()
            .any(|definition| priority(definition).is_none());
    let highest = priority(&definitions[0]);
    let leaders = definitions.partition_point(|definition| priority(definition) == highest);
    let leading_definitions = &definitions[..leaders];
    let (value, winner) = if no_order {
        (
            ConfigValue::Unknown {
                reason: UnknownReason::Unavailable,
            },
            CandidateStatus::Contending,
        )
    } else if leading_definitions
        .iter()
        .all(|definition| definition.value == definitions[0].value)
    {
        (
            definitions[0].value.clone(),
            if leaders == 1 || !matches!(definitions[0].value, ConfigValue::Redacted {}) {
                CandidateStatus::Selected
            } else {
                CandidateStatus::Contending
            },
        )
    } else if leading_definitions.iter().any(|definition| {
        matches!(
            definition.value,
            ConfigValue::Unknown { .. } | ConfigValue::Redacted {}
        )
    }) {
        (
            ConfigValue::Unknown {
                reason: if secret {
                    UnknownReason::Secret
                } else {
                    UnknownReason::Unavailable
                },
            },
            CandidateStatus::Contending,
        )
    } else {
        (
            ConfigValue::Conflict {
                definitions: leading_definitions
                    .iter()
                    .map(|definition| definition.source.clone())
                    .collect(),
            },
            CandidateStatus::Contending,
        )
    };
    let candidates = definitions
        .into_iter()
        .enumerate()
        .map(|(index, definition)| {
            let status = if no_order || index < leaders {
                winner
            } else {
                CandidateStatus::Overridden
            };
            ResolutionCandidate { definition, status }
        })
        .collect();
    Resolution {
        key: key.clone(),
        value,
        candidates,
    }
}
