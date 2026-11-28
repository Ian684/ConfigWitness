use super::{Binding, Node, PythonParseError, Reader};
use crate::{ConfigValue, Scalar, SourceSpan, dotenv::looks_sensitive};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct PythonSettingsClass {
    pub class_name: String,
    pub env_prefix: Option<String>,
    pub env_nested_delimiter: Option<String>,
    pub case_sensitive: Option<bool>,
    pub env_ignore_empty: Option<bool>,
    pub fields: Vec<PythonSettingsField>,
    pub coverage_gaps: Vec<SourceSpan>,
}

#[derive(Debug, Serialize)]
pub struct PythonSettingsField {
    pub name: String,
    pub kind: Option<&'static str>,
    pub environment_name: Option<String>,
    pub environment_names: Vec<String>,
    pub default: ConfigValue,
    pub integer_minimum: Option<i64>,
    pub integer_maximum: Option<i64>,
    pub source: SourceSpan,
}

impl Reader<'_> {
    pub(super) fn settings_class(
        &self,
        statement: Node<'_>,
    ) -> Result<Option<PythonSettingsClass>, PythonParseError> {
        let Some(bases) = statement.child_by_field_name("superclasses") else {
            return Ok(None);
        };
        if bases.named_child_count() != 1
            || bases.named_child(0).and_then(|node| self.binding(node))
                != Some(Binding::BaseSettings)
        {
            return Ok(None);
        }
        let name = statement
            .child_by_field_name("name")
            .ok_or(PythonParseError::Syntax)?;
        let body = statement
            .child_by_field_name("body")
            .ok_or(PythonParseError::Syntax)?;
        let mut class = PythonSettingsClass {
            class_name: self.text(name).to_owned(),
            env_prefix: Some(String::new()),
            env_nested_delimiter: None,
            case_sensitive: Some(false),
            env_ignore_empty: Some(false),
            fields: Vec::new(),
            coverage_gaps: Vec::new(),
        };
        for item in body.named_children(&mut body.walk()).filter_map(assignment) {
            if item
                .child_by_field_name("left")
                .is_some_and(|node| self.text(node) == "model_config")
            {
                self.settings_config(item, &mut class)?;
            }
        }
        for item in body.named_children(&mut body.walk()) {
            let Some(field) = assignment(item) else {
                if matches!(
                    item.kind(),
                    "decorated_definition" | "function_definition" | "class_definition"
                ) {
                    class.coverage_gaps.push(self.span(item)?);
                }
                continue;
            };
            let name = field
                .child_by_field_name("left")
                .ok_or(PythonParseError::Syntax)?;
            let name = self.text(name);
            if name == "model_config" || name.starts_with('_') {
                continue;
            }
            let Some(annotation) = field.child_by_field_name("type") else {
                class.coverage_gaps.push(self.span(field)?);
                continue;
            };
            let kind = self.settings_kind(annotation, name);
            let (field_spec, incomplete) =
                self.settings_field(field, name, kind, class.env_prefix.as_deref())?;
            if incomplete {
                class.coverage_gaps.push(self.span(field)?);
            }
            class.fields.push(field_spec);
        }
        Ok(Some(class))
    }

    fn settings_kind(&self, annotation: Node<'_>, field_name: &str) -> Option<&'static str> {
        let spelling = self.text(annotation).trim();
        let scalar = match spelling.split_once('|') {
            Some((left, right)) => match (left.trim(), right.trim()) {
                ("None", scalar) | (scalar, "None") => scalar,
                _ => return None,
            },
            None => spelling,
        };
        if scalar == field_name
            || self.shadowed.contains(scalar)
            || self.aliases.contains_key(scalar)
        {
            return None;
        }
        match scalar {
            "str" => Some("string"),
            "int" => Some("integer"),
            "bool" => Some("boolean"),
            _ => None,
        }
    }

    fn settings_config(
        &self,
        field: Node<'_>,
        class: &mut PythonSettingsClass,
    ) -> Result<(), PythonParseError> {
        class.env_prefix = Some(String::new());
        class.case_sensitive = Some(false);
        class.env_ignore_empty = Some(false);
        class.env_nested_delimiter = None;
        let arguments = field
            .child_by_field_name("right")
            .and_then(|node| self.bound_call(node, Binding::SettingsConfigDict));
        let Some(arguments) = arguments else {
            class.env_prefix = None;
            class.case_sensitive = None;
            class.env_ignore_empty = None;
            class.env_nested_delimiter = None;
            class.coverage_gaps.push(self.span(field)?);
            return Ok(());
        };
        let mut complete = true;
        for operand in arguments.named_children(&mut arguments.walk()) {
            let Some((name, value)) = self.keyword(operand) else {
                complete = false;
                continue;
            };
            match name {
                "env_prefix" => {
                    class.env_prefix = self.literal_string(value).map(str::to_owned);
                    complete &= class.env_prefix.is_some();
                }
                "case_sensitive" | "env_ignore_empty" => {
                    let flag = match self.literal(value) {
                        ConfigValue::Known {
                            value: Scalar::Boolean(value),
                        } => Some(value),
                        _ => None,
                    };
                    if name == "case_sensitive" {
                        class.case_sensitive = flag;
                    } else {
                        class.env_ignore_empty = flag;
                    }
                    complete &= flag.is_some();
                }
                "env_nested_delimiter" => {
                    class.env_nested_delimiter = self.literal_string(value).map(str::to_owned);
                    complete &= class.env_nested_delimiter.is_some() || value.kind() == "none";
                }
                _ => complete = false,
            }
        }
        if !complete {
            class.coverage_gaps.push(self.span(field)?);
        }
        Ok(())
    }

    fn settings_field(
        &self,
        node: Node<'_>,
        name: &str,
        kind: Option<&'static str>,
        prefix: Option<&str>,
    ) -> Result<(PythonSettingsField, bool), PythonParseError> {
        let mut complete = kind.is_some();
        let mut spec = PythonSettingsField {
            name: name.to_owned(),
            kind,
            environment_name: prefix.map(|prefix| format!("{prefix}{name}")),
            environment_names: Vec::new(),
            default: ConfigValue::Missing {},
            integer_minimum: None,
            integer_maximum: None,
            source: self.span(node)?,
        };
        if let Some(initializer) = node.child_by_field_name("right") {
            if let Some(arguments) = self.bound_call(initializer, Binding::Field) {
                let mut alias = None;
                let mut validation_alias = None;
                let mut default_seen = false;
                for operand in arguments.named_children(&mut arguments.walk()) {
                    let Some((option, value)) = self.keyword(operand) else {
                        if !default_seen
                            && operand.kind() != "list_splat"
                            && operand.kind() != "dictionary_splat"
                        {
                            spec.default = self.settings_default(operand);
                            default_seen = true;
                        } else {
                            complete = false;
                        }
                        continue;
                    };
                    match option {
                        "alias" if value.kind() != "none" => {
                            alias =
                                Some(self.literal_string(value).map(|name| vec![name.to_owned()]))
                        }
                        "validation_alias" if value.kind() != "none" => {
                            validation_alias = Some(self.validation_aliases(value))
                        }
                        "alias" | "validation_alias" => {}
                        "default" if !default_seen => {
                            spec.default = self.settings_default(value);
                            default_seen = true;
                        }
                        "ge" | "le" if kind == Some("integer") => {
                            if let ConfigValue::Known {
                                value: Scalar::Integer(bound),
                            } = self.literal(value)
                            {
                                if option == "ge" {
                                    spec.integer_minimum = Some(bound);
                                } else {
                                    spec.integer_maximum = Some(bound);
                                }
                            } else {
                                complete = false;
                            }
                        }
                        _ => complete = false,
                    }
                }
                if let Some(names) = validation_alias.or(alias) {
                    complete &= names.is_some();
                    spec.environment_names = names.unwrap_or_default();
                    spec.environment_name = spec.environment_names.first().cloned();
                }
            } else {
                spec.default = self.settings_default(initializer);
            }
        }
        if matches!(spec.default, ConfigValue::Unknown { .. }) {
            complete = false;
        }
        if spec.environment_names.is_empty() {
            spec.environment_names.extend(spec.environment_name.clone());
        }
        if looks_sensitive(name)
            || spec
                .environment_names
                .iter()
                .any(|name| looks_sensitive(name))
        {
            spec.default = ConfigValue::Redacted {};
        }
        Ok((spec, !complete))
    }

    fn validation_aliases(&self, value: Node<'_>) -> Option<Vec<String>> {
        if let Some(name) = self.literal_string(value) {
            return Some(vec![name.to_owned()]);
        }
        let args = self.bound_call(value, Binding::AliasChoices)?;
        let names = args
            .named_children(&mut args.walk())
            .filter(|node| node.kind() != "comment")
            .map(|node| self.literal_string(node).map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        (!names.is_empty()).then_some(names)
    }

    fn settings_default(&self, node: Node<'_>) -> ConfigValue {
        if self.text(node) == "..." {
            ConfigValue::Missing {}
        } else {
            self.literal(node)
        }
    }

    fn bound_call<'a>(&self, node: Node<'a>, binding: Binding) -> Option<Node<'a>> {
        if node.kind() != "call" || self.binding(node.child_by_field_name("function")?)? != binding
        {
            return None;
        }
        node.child_by_field_name("arguments")
    }

    fn keyword<'a>(&self, node: Node<'a>) -> Option<(&str, Node<'a>)> {
        if node.kind() != "keyword_argument" {
            return None;
        }
        Some((
            self.text(node.child_by_field_name("name")?),
            node.child_by_field_name("value")?,
        ))
    }
}

fn assignment(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() != "expression_statement" {
        return None;
    }
    node.named_child(0)
        .filter(|node| node.kind() == "assignment")
}
