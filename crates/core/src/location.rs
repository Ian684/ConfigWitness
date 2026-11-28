use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelativePath(String);

impl RelativePath {
    pub fn new(path: impl Into<String>) -> Result<Self, &'static str> {
        let path = path.into();
        if path.len() > 4096 || path.split('/').any(invalid_component) {
            return Err("expected a portable repository-relative path");
        }
        Ok(Self(path))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn invalid_component(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or_default().trim_end();
    let device = stem.to_ascii_uppercase();
    let reserved_numbered = ["COM", "LPT"].iter().any(|prefix| {
        device.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    component.is_empty()
        || component.ends_with(['.', ' '])
        || component
            .chars()
            .any(|ch| ch.is_control() || "\\:*?\"<>|".contains(ch))
        || matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || reserved_numbered
}

impl TryFrom<String> for RelativePath {
    type Error = &'static str;

    fn try_from(path: String) -> Result<Self, Self::Error> {
        Self::new(path)
    }
}

impl From<RelativePath> for String {
    fn from(path: RelativePath) -> Self {
        path.0
    }
}

impl fmt::Display for RelativePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Byte offsets are zero-based and half-open. Lines and columns are one-based.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "SpanFields")]
pub struct SourceSpan {
    pub path: RelativePath,
    start_byte: u64,
    end_byte: u64,
    line: u32,
    column: u32,
    pub revision: Option<String>,
}

impl SourceSpan {
    pub fn new(
        path: impl Into<String>,
        start_byte: u64,
        end_byte: u64,
        line: u32,
        column: u32,
    ) -> Result<Self, &'static str> {
        Self::try_from(SpanFields {
            path: RelativePath::new(path)?,
            start_byte,
            end_byte,
            line,
            column,
            revision: None,
        })
    }

    pub fn bytes(&self) -> std::ops::Range<u64> {
        self.start_byte..self.end_byte
    }

    pub fn line_column(&self) -> (u32, u32) {
        (self.line, self.column)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpanFields {
    path: RelativePath,
    start_byte: u64,
    end_byte: u64,
    line: u32,
    column: u32,
    revision: Option<String>,
}

impl TryFrom<SpanFields> for SourceSpan {
    type Error = &'static str;

    fn try_from(fields: SpanFields) -> Result<Self, Self::Error> {
        if fields.end_byte < fields.start_byte || fields.line == 0 || fields.column == 0 {
            return Err("invalid source coordinates");
        }
        Ok(Self {
            path: fields.path,
            start_byte: fields.start_byte,
            end_byte: fields.end_byte,
            line: fields.line,
            column: fields.column,
            revision: fields.revision,
        })
    }
}
