use crate::{ConfigValue, KeyId, Scalar, SourceSpan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum RuleCode {
    CW001,
    CW002,
    CW003,
    CW004,
    CW005,
    CW006,
    CW007,
    CW008,
    CW009,
    CW010,
}

impl RuleCode {
    pub fn title(self) -> &'static str {
        match self {
            Self::CW001 => "Required setting",
            Self::CW002 => "Setting type or format",
            Self::CW003 => "Overridden setting",
            Self::CW004 => "Unresolved reference",
            Self::CW005 => "Cross-scope consistency",
            Self::CW006 => "Feature dependency",
            Self::CW007 => "Service connection contract",
            Self::CW008 => "Scenario drift",
            Self::CW009 => "Potentially unused setting",
            Self::CW010 => "Configuration coverage",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Note,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticStatus {
    ProvenInModel,
    Candidate,
    RuntimeConfirmed,
    Inconclusive,
}

#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    pub fingerprint: String,
    pub rule: RuleCode,
    pub rule_id: String,
    pub status: DiagnosticStatus,
    pub severity: Severity,
    pub message: &'static str,
    pub sources: Vec<SourceSpan>,
    pub keys: Vec<KeyId>,
}

impl Finding {
    pub(crate) fn new(
        rule: RuleCode,
        rule_id: &str,
        status: DiagnosticStatus,
        severity: Severity,
        keys: Vec<KeyId>,
        sources: Vec<SourceSpan>,
    ) -> Self {
        let mut hash = Sha256::new();
        hash.update(format!("{rule:?}\n{rule_id}\n"));
        for key in &keys {
            hash.update(format!("{:?}\n{}\n{}\n", key.scope, key.owner, key.name));
        }
        for source in &sources {
            hash.update(source.path.as_str());
            hash.update(b"\n");
        }
        let message = match status {
            DiagnosticStatus::ProvenInModel | DiagnosticStatus::RuntimeConfirmed => {
                "Configuration violates the selected rule."
            }
            DiagnosticStatus::Candidate => "Review this setting within the supported scan scope.",
            DiagnosticStatus::Inconclusive => {
                "Available evidence cannot establish whether the rule holds."
            }
        };
        Self {
            fingerprint: format!("{:x}", hash.finalize()),
            rule,
            rule_id: rule_id.into(),
            status,
            severity,
            message,
            sources,
            keys,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RuleVersion {
    #[serde(rename = "confsequence-rules/1", alias = "configwitness-rules/1")]
    V1,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuleBook {
    pub schema_version: RuleVersion,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub code: RuleCode,
    pub severity: Severity,
    pub when: Option<RuleExpr>,
    pub requires: RuleExpr,
    pub source: Option<SourceSpan>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleValue {
    Key { key: KeyId },
    Literal { value: Scalar },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarType {
    String,
    Integer,
    Boolean,
}

impl ScalarType {
    fn of(value: &Scalar) -> Self {
        match value {
            Scalar::String(_) => Self::String,
            Scalar::Integer(_) => Self::Integer,
            Scalar::Boolean(_) => Self::Boolean,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleExpr {
    Exists {
        key: KeyId,
    },
    Truthy {
        value: RuleValue,
    },
    IsType {
        value: RuleValue,
        expected: ScalarType,
    },
    Compare {
        operation: Comparison,
        left: RuleValue,
        right: RuleValue,
    },
    OneOf {
        value: RuleValue,
        allowed: Vec<Scalar>,
    },
    Range {
        value: RuleValue,
        minimum: i64,
        maximum: i64,
    },
    And {
        terms: Vec<RuleExpr>,
    },
    Or {
        terms: Vec<RuleExpr>,
    },
    Not {
        term: Box<RuleExpr>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleError {
    Format,
    Limit,
    Type,
    Duplicate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Truth {
    True,
    False,
    Unknown,
}

impl Truth {
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::False, _) | (_, Self::False) => Self::False,
            (Self::True, Self::True) => Self::True,
            _ => Self::Unknown,
        }
    }

    pub fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::True, _) | (_, Self::True) => Self::True,
            (Self::False, Self::False) => Self::False,
            _ => Self::Unknown,
        }
    }

    pub fn negate(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Unknown => Self::Unknown,
        }
    }
}

impl From<bool> for Truth {
    fn from(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }
}

impl RuleBook {
    pub fn parse_json(bytes: &[u8]) -> Result<Self, RuleError> {
        if bytes.len() > 128 * 1024 {
            return Err(RuleError::Limit);
        }
        let book: Self = serde_json::from_slice(bytes).map_err(|_| RuleError::Format)?;
        if book.rules.len() > 128 {
            return Err(RuleError::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut remaining = 4096;
        for rule in &book.rules {
            if !valid_name(&rule.id, 96)
                || !rule
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
            {
                return Err(RuleError::Format);
            }
            if !ids.insert(rule.id.as_str()) {
                return Err(RuleError::Duplicate);
            }
            for expression in rule.when.iter().chain(std::iter::once(&rule.requires)) {
                expression.validate(0, &mut remaining)?;
            }
        }
        Ok(book)
    }
}

fn valid_name(value: &str, length: usize) -> bool {
    !value.is_empty() && value.len() <= length && !value.chars().any(char::is_control)
}

pub(crate) fn validate_key(key: &KeyId) -> Result<(), RuleError> {
    if valid_name(&key.owner, 4096) && valid_name(&key.name, 256) {
        Ok(())
    } else {
        Err(RuleError::Format)
    }
}

pub(crate) fn validate_scalar(value: &Scalar) -> Result<(), RuleError> {
    if matches!(value, Scalar::String(value) if value.len() > 4096) {
        return Err(RuleError::Limit);
    }
    Ok(())
}

impl RuleValue {
    fn validate(&self) -> Result<Option<ScalarType>, RuleError> {
        match self {
            Self::Key { key } => {
                validate_key(key)?;
                Ok(None)
            }
            Self::Literal { value } => {
                validate_scalar(value)?;
                Ok(Some(ScalarType::of(value)))
            }
        }
    }

    fn value<'a>(&'a self, values: &'a BTreeMap<KeyId, ConfigValue>) -> Option<&'a Scalar> {
        match self {
            Self::Key { key } => match values.get(key)? {
                ConfigValue::Known { value } => Some(value),
                _ => None,
            },
            Self::Literal { value } => Some(value),
        }
    }

    fn keys<'a>(&'a self, output: &mut BTreeSet<&'a KeyId>) {
        if let Self::Key { key } = self {
            output.insert(key);
        }
    }
}

impl RuleExpr {
    pub(crate) fn validate(&self, depth: usize, remaining: &mut usize) -> Result<(), RuleError> {
        if depth > 24 || *remaining == 0 {
            return Err(RuleError::Limit);
        }
        *remaining -= 1;
        match self {
            Self::Exists { key } => validate_key(key)?,
            Self::Truthy { value } | Self::IsType { value, .. } => {
                value.validate()?;
            }
            Self::Compare {
                operation,
                left,
                right,
            } => {
                let left = left.validate()?;
                let right = right.validate()?;
                if let (Some(left), Some(right)) = (left, right)
                    && (left != right
                        || (left == ScalarType::Boolean
                            && !matches!(operation, Comparison::Equal | Comparison::NotEqual)))
                {
                    return Err(RuleError::Type);
                }
            }
            Self::OneOf { value, allowed } => {
                if allowed.is_empty() || allowed.len() > 128 {
                    return Err(RuleError::Limit);
                }
                let kind = ScalarType::of(&allowed[0]);
                if value.validate()?.is_some_and(|value| value != kind)
                    || allowed.iter().any(|value| ScalarType::of(value) != kind)
                {
                    return Err(RuleError::Type);
                }
                for value in allowed {
                    validate_scalar(value)?;
                }
            }
            Self::Range {
                value,
                minimum,
                maximum,
            } => {
                if minimum > maximum
                    || value
                        .validate()?
                        .is_some_and(|kind| kind != ScalarType::Integer)
                {
                    return Err(RuleError::Type);
                }
            }
            Self::And { terms } | Self::Or { terms } => {
                if terms.is_empty() || terms.len() > 128 {
                    return Err(RuleError::Limit);
                }
                for term in terms {
                    term.validate(depth + 1, remaining)?;
                }
            }
            Self::Not { term } => term.validate(depth + 1, remaining)?,
        }
        Ok(())
    }

    pub fn keys(&self) -> BTreeSet<&KeyId> {
        let mut output = BTreeSet::new();
        self.collect_keys(&mut output);
        output
    }

    fn collect_keys<'a>(&'a self, output: &mut BTreeSet<&'a KeyId>) {
        match self {
            Self::Exists { key } => {
                output.insert(key);
            }
            Self::Truthy { value }
            | Self::IsType { value, .. }
            | Self::OneOf { value, .. }
            | Self::Range { value, .. } => value.keys(output),
            Self::Compare { left, right, .. } => {
                left.keys(output);
                right.keys(output);
            }
            Self::And { terms } | Self::Or { terms } => {
                for term in terms {
                    term.collect_keys(output);
                }
            }
            Self::Not { term } => term.collect_keys(output),
        }
    }

    pub fn evaluate(&self, values: &BTreeMap<KeyId, ConfigValue>) -> Truth {
        match self {
            Self::Exists { key } => match values.get(key) {
                Some(ConfigValue::Known { .. } | ConfigValue::Null {}) => Truth::True,
                Some(ConfigValue::Missing {}) => Truth::False,
                _ => Truth::Unknown,
            },
            Self::Truthy { value } => match value.value(values) {
                Some(Scalar::String(value)) => (!value.is_empty()).into(),
                Some(Scalar::Integer(value)) => (*value != 0).into(),
                Some(Scalar::Boolean(value)) => (*value).into(),
                None => match value {
                    RuleValue::Key { key }
                        if matches!(values.get(key), Some(ConfigValue::Null {})) =>
                    {
                        Truth::False
                    }
                    _ => Truth::Unknown,
                },
            },
            Self::IsType { value, expected } => {
                value.value(values).map_or(Truth::Unknown, |value| {
                    (ScalarType::of(value) == *expected).into()
                })
            }
            Self::Compare {
                operation,
                left,
                right,
            } => match (left.value(values), right.value(values)) {
                (Some(left), Some(right)) => compare(*operation, left, right),
                _ => Truth::Unknown,
            },
            Self::OneOf { value, allowed } => value
                .value(values)
                .map_or(Truth::Unknown, |value| allowed.contains(value).into()),
            Self::Range {
                value,
                minimum,
                maximum,
            } => match value.value(values) {
                Some(Scalar::Integer(value)) => (minimum..=maximum).contains(&value).into(),
                Some(_) => Truth::False,
                None => Truth::Unknown,
            },
            Self::And { terms } => terms.iter().fold(Truth::True, |result, term| {
                result.and(term.evaluate(values))
            }),
            Self::Or { terms } => terms.iter().fold(Truth::False, |result, term| {
                result.or(term.evaluate(values))
            }),
            Self::Not { term } => term.evaluate(values).negate(),
        }
    }
}

fn compare(operation: Comparison, left: &Scalar, right: &Scalar) -> Truth {
    let order = match (left, right) {
        (Scalar::Integer(left), Scalar::Integer(right)) => left.cmp(right),
        (Scalar::String(left), Scalar::String(right)) => left.cmp(right),
        (Scalar::Boolean(left), Scalar::Boolean(right))
            if matches!(operation, Comparison::Equal | Comparison::NotEqual) =>
        {
            left.cmp(right)
        }
        _ => return Truth::Unknown,
    };
    match operation {
        Comparison::Equal => order.is_eq(),
        Comparison::NotEqual => order.is_ne(),
        Comparison::Less => order.is_lt(),
        Comparison::LessEqual => order.is_le(),
        Comparison::Greater => order.is_gt(),
        Comparison::GreaterEqual => order.is_ge(),
    }
    .into()
}

impl Rule {
    pub fn keys(&self) -> BTreeSet<&KeyId> {
        self.when
            .iter()
            .chain(std::iter::once(&self.requires))
            .flat_map(RuleExpr::keys)
            .collect()
    }

    pub fn applies(&self, values: &BTreeMap<KeyId, ConfigValue>) -> Truth {
        self.when
            .as_ref()
            .map_or(Truth::True, |when| when.evaluate(values))
    }

    pub fn satisfied(&self, values: &BTreeMap<KeyId, ConfigValue>) -> Truth {
        self.applies(values)
            .negate()
            .or(self.requires.evaluate(values))
    }
}

pub fn evaluate_rules(rules: &[Rule], values: &BTreeMap<KeyId, ConfigValue>) -> Vec<Finding> {
    rules
        .iter()
        .filter_map(|rule| {
            let status = match rule.satisfied(values) {
                Truth::True => return None,
                Truth::False => DiagnosticStatus::ProvenInModel,
                Truth::Unknown => DiagnosticStatus::Inconclusive,
            };
            let keys = rule.keys().into_iter().cloned().collect();
            Some(Finding::new(
                rule.code,
                &rule.id,
                status,
                rule.severity,
                keys,
                rule.source.iter().cloned().collect(),
            ))
        })
        .collect()
}
