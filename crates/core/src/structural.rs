use crate::compose_yaml::{Node, Yaml, read_yaml_without_aliases};
use crate::{ComposeYamlError, RelativePath, SourceSpan};
use saphyr_parser::ScalarStyle;
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, fmt, ops::Range};
use toml_edit::{ImDocument, Item, Table, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuralFormat {
    Json,
    Yaml,
    Toml,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuralPath {
    Key(String),
    Index(usize),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuralKind {
    Mapping,
    Sequence,
    String,
    Number,
    Boolean,
    Null,
    Datetime,
}

#[derive(Debug, Serialize)]
pub struct StructuralNode {
    pub path: Vec<StructuralPath>,
    pub kind: StructuralKind,
    pub source: Option<SourceSpan>,
}

#[derive(Debug, Serialize)]
pub struct StructuralDocument {
    pub format: StructuralFormat,
    pub nodes: Vec<StructuralNode>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StructuralError {
    Limit,
    Malformed,
    Unsupported,
}

/// Observe structure and source ranges without exporting scalar contents.
pub fn parse_structure(
    format: StructuralFormat,
    input: &str,
    path: &RelativePath,
    max_bytes: usize,
) -> Result<StructuralDocument, StructuralError> {
    if input.len() > max_bytes.min(1024 * 1024) {
        return Err(StructuralError::Limit);
    }
    let characters = input
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(input.len()))
        .collect();
    let lines = std::iter::once(0)
        .chain(input.match_indices('\n').map(|(index, _)| index + 1))
        .collect();
    let mut visitor = Recorder {
        input,
        file: path,
        lines,
        characters,
        path: Vec::new(),
        path_cost: 0,
        remaining_paths: 16 * 1024 * 1024,
        nodes: Vec::new(),
    };
    match format {
        StructuralFormat::Json => {
            let raw = serde_json::from_str(input).map_err(|_| StructuralError::Malformed)?;
            visitor.json(raw)?;
        }
        StructuralFormat::Yaml => {
            let yaml = read_yaml_without_aliases(input).map_err(|error| match error {
                ComposeYamlError::Limit => StructuralError::Limit,
                ComposeYamlError::Unsupported => StructuralError::Unsupported,
                _ => StructuralError::Malformed,
            })?;
            visitor.yaml(&yaml)?;
        }
        StructuralFormat::Toml => {
            let toml = ImDocument::parse(input).map_err(|_| StructuralError::Malformed)?;
            visitor.table(toml.as_table())?;
        }
    }
    Ok(StructuralDocument {
        format,
        nodes: visitor.nodes,
    })
}

struct Recorder<'a> {
    input: &'a str,
    file: &'a RelativePath,
    lines: Vec<usize>,
    characters: Vec<usize>,
    path: Vec<StructuralPath>,
    path_cost: usize,
    remaining_paths: usize,
    nodes: Vec<StructuralNode>,
}

impl Recorder<'_> {
    fn append(
        &mut self,
        kind: StructuralKind,
        bytes: Option<Range<usize>>,
    ) -> Result<(), StructuralError> {
        if self.nodes.len() >= 65536 {
            return Err(StructuralError::Limit);
        }
        self.remaining_paths = self
            .remaining_paths
            .checked_sub(self.path_cost)
            .ok_or(StructuralError::Limit)?;
        let source = bytes
            .map(|bytes| {
                if self.input.get(bytes.clone()).is_none() {
                    return Err(StructuralError::Malformed);
                }
                let line = self.lines.partition_point(|start| *start <= bytes.start);
                let column = self
                    .characters
                    .partition_point(|offset| *offset < bytes.start)
                    - self
                        .characters
                        .partition_point(|offset| *offset < self.lines[line - 1]);
                SourceSpan::new(
                    self.file.as_str(),
                    bytes.start as u64,
                    bytes.end as u64,
                    line as u32,
                    column as u32 + 1,
                )
                .map_err(|_| StructuralError::Malformed)
            })
            .transpose()?;
        self.nodes.push(StructuralNode {
            path: self.path.clone(),
            kind,
            source,
        });
        Ok(())
    }

    fn child(
        &mut self,
        segment: StructuralPath,
        visit: impl FnOnce(&mut Self) -> Result<(), StructuralError>,
    ) -> Result<(), StructuralError> {
        if self.path.len() >= 31 {
            return Err(StructuralError::Limit);
        }
        let cost = size_of::<StructuralPath>()
            + match &segment {
                StructuralPath::Key(key) => key.len(),
                StructuralPath::Index(_) => 0,
            };
        self.path_cost += cost;
        self.path.push(segment);
        let result = visit(self);
        self.path.pop();
        self.path_cost -= cost;
        result
    }

    fn json(&mut self, raw: &RawValue) -> Result<(), StructuralError> {
        let value = raw.get();
        let start = (value.as_ptr() as usize)
            .checked_sub(self.input.as_ptr() as usize)
            .ok_or(StructuralError::Malformed)?;
        let bytes = Some(start..start + value.len());
        let kind = match value.as_bytes().first() {
            Some(b'{') => StructuralKind::Mapping,
            Some(b'[') => StructuralKind::Sequence,
            Some(b'"') => StructuralKind::String,
            Some(b't' | b'f') => StructuralKind::Boolean,
            Some(b'n') => StructuralKind::Null,
            Some(b'-' | b'0'..=b'9') => StructuralKind::Number,
            _ => return Err(StructuralError::Malformed),
        };
        self.append(kind, bytes)?;
        match kind {
            StructuralKind::Mapping => {
                let fields: JsonFields<'_> =
                    serde_json::from_str(value).map_err(|_| StructuralError::Malformed)?;
                for (key, item) in fields.0 {
                    self.child(StructuralPath::Key(key), |visitor| visitor.json(item))?;
                }
            }
            StructuralKind::Sequence => {
                let items: Vec<&RawValue> =
                    serde_json::from_str(value).map_err(|_| StructuralError::Malformed)?;
                for (index, item) in items.into_iter().enumerate() {
                    self.child(StructuralPath::Index(index), |visitor| visitor.json(item))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn yaml(&mut self, node: &Node<'_>) -> Result<(), StructuralError> {
        let position = |index| {
            self.characters
                .get(index)
                .copied()
                .ok_or(StructuralError::Malformed)
        };
        let bytes = Some(position(node.span.start.index())?..position(node.span.end.index())?);
        match &node.value {
            Yaml::Scalar(text, style) => self.append(yaml_scalar(text, *style), bytes),
            Yaml::Map(items) => {
                self.append(StructuralKind::Mapping, bytes)?;
                for (key, item) in items {
                    self.child(StructuralPath::Key(key.to_string()), |visitor| {
                        visitor.yaml(item)
                    })?;
                }
                Ok(())
            }
            Yaml::List(items) => {
                self.append(StructuralKind::Sequence, bytes)?;
                for (index, item) in items.iter().enumerate() {
                    self.child(StructuralPath::Index(index), |visitor| visitor.yaml(item))?;
                }
                Ok(())
            }
        }
    }

    fn table(&mut self, table: &Table) -> Result<(), StructuralError> {
        self.append(StructuralKind::Mapping, table.span())?;
        for (key, item) in table {
            self.child(StructuralPath::Key(key.to_owned()), |visitor| {
                visitor.toml_item(item)
            })?;
        }
        Ok(())
    }

    fn toml_item(&mut self, item: &Item) -> Result<(), StructuralError> {
        match item {
            Item::Table(table) => self.table(table),
            Item::ArrayOfTables(tables) => {
                self.append(StructuralKind::Sequence, tables.span())?;
                for (index, table) in tables.iter().enumerate() {
                    self.child(StructuralPath::Index(index), |visitor| visitor.table(table))?;
                }
                Ok(())
            }
            Item::Value(value) => self.toml_value(value),
            Item::None => Err(StructuralError::Malformed),
        }
    }

    fn toml_value(&mut self, value: &Value) -> Result<(), StructuralError> {
        let span = value.span();
        match value {
            Value::String(_) => self.append(StructuralKind::String, span),
            Value::Integer(_) | Value::Float(_) => self.append(StructuralKind::Number, span),
            Value::Boolean(_) => self.append(StructuralKind::Boolean, span),
            Value::Datetime(_) => self.append(StructuralKind::Datetime, span),
            Value::Array(values) => {
                self.append(StructuralKind::Sequence, span)?;
                for (index, value) in values.iter().enumerate() {
                    self.child(StructuralPath::Index(index), |visitor| {
                        visitor.toml_value(value)
                    })?;
                }
                Ok(())
            }
            Value::InlineTable(values) => {
                self.append(StructuralKind::Mapping, span)?;
                for (key, value) in values.iter() {
                    self.child(StructuralPath::Key(key.to_owned()), |visitor| {
                        visitor.toml_value(value)
                    })?;
                }
                Ok(())
            }
        }
    }
}

struct JsonFields<'a>(BTreeMap<String, &'a RawValue>);

impl<'a> Deserialize<'a> for JsonFields<'a> {
    fn deserialize<D: Deserializer<'a>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'a> de::Visitor<'a> for Fields {
            type Value = JsonFields<'a>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<M: de::MapAccess<'a>>(
                self,
                mut input: M,
            ) -> Result<Self::Value, M::Error> {
                let mut fields = BTreeMap::new();
                while let Some((key, value)) = input.next_entry()? {
                    if fields.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate JSON key"));
                    }
                }
                Ok(JsonFields(fields))
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

fn yaml_scalar(text: &str, style: ScalarStyle) -> StructuralKind {
    if style != ScalarStyle::Plain {
        return StructuralKind::String;
    }
    match text {
        "" | "~" | "null" | "Null" | "NULL" => StructuralKind::Null,
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => StructuralKind::Boolean,
        ".inf" | ".Inf" | ".INF" | "-.inf" | "-.Inf" | "-.INF" | "+.inf" | "+.Inf" | "+.INF"
        | ".nan" | ".NaN" | ".NAN" => StructuralKind::Number,
        _ if text.bytes().any(|byte| byte.is_ascii_digit())
            && (text.parse::<f64>().is_ok()
                || text.strip_prefix("0o").is_some_and(|rest| {
                    !rest.is_empty() && rest.bytes().all(|byte| matches!(byte, b'0'..=b'7'))
                })
                || text.strip_prefix("0x").is_some_and(|rest| {
                    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_hexdigit())
                })) =>
        {
            StructuralKind::Number
        }
        _ => StructuralKind::String,
    }
}
