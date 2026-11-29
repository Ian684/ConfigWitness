use crate::dotenv::looks_sensitive;
use crate::{ConfigValue, RelativePath, Scalar, SourceSpan, UnknownReason};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::{Node, Parser};

#[path = "python_settings.rs"]
mod settings;
pub use settings::{PythonSettingsClass, PythonSettingsField};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PythonReadKind {
    Getenv,
    EnvironGet,
    EnvironSubscript,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PythonCast {
    Int,
    Bool,
}

#[derive(Debug, Serialize)]
pub struct PythonRead {
    pub key: Option<String>,
    pub kind: PythonReadKind,
    pub default: ConfigValue,
    pub cast: Option<PythonCast>,
    pub source: SourceSpan,
    pub guard: Option<PythonGuard>,
    pub function: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PythonGuard {
    pub condition_key: String,
    pub condition_source: SourceSpan,
    pub condition_cast: Option<PythonCast>,
    pub truthy: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct PythonEnv {
    pub reads: Vec<PythonRead>,
    pub settings: Vec<PythonSettingsClass>,
    pub coverage_gaps: Vec<SourceSpan>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum PythonParseError {
    Limit,
    Syntax,
    Parser,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Binding {
    Os,
    Getenv,
    Environ,
    EnvironGet,
    BaseSettings,
    SettingsConfigDict,
    Field,
    AliasChoices,
}

/// Find direct environment reads without executing Python.
/// Module-level reads and function-local imports are tracked in statement order.
pub fn parse_python_env(
    input: &str,
    path: &RelativePath,
    max_bytes: usize,
) -> Result<PythonEnv, PythonParseError> {
    parse_python_env_with_calls(input, path, max_bytes).map(|(document, _)| document)
}

pub(crate) fn parse_python_env_with_calls(
    input: &str,
    path: &RelativePath,
    max_bytes: usize,
) -> Result<(PythonEnv, BTreeSet<u64>), PythonParseError> {
    if input.len() > max_bytes.min(1024 * 1024) {
        return Err(PythonParseError::Limit);
    }
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|_| PythonParseError::Parser)?;
    let tree = parser.parse(input, None).ok_or(PythonParseError::Parser)?;
    let root = tree.root_node();
    if root.has_error() {
        return Err(PythonParseError::Syntax);
    }
    let mut reader = Reader {
        input,
        path,
        aliases: BTreeMap::new(),
        shadowed: BTreeSet::new(),
        read_assignments: BTreeMap::new(),
        result: PythonEnv::default(),
        function: None,
    };
    if let Some(document) = reader.direct_guarded_call(root)? {
        let reachable = document
            .reads
            .iter()
            .filter(|read| read.kind == PythonReadKind::EnvironSubscript)
            .map(|read| read.source.bytes().start)
            .collect();
        return Ok((document, reachable));
    }
    for statement in root.named_children(&mut root.walk()) {
        reader.statement(statement)?;
    }
    Ok((reader.result, BTreeSet::new()))
}

struct Reader<'a> {
    input: &'a str,
    path: &'a RelativePath,
    aliases: BTreeMap<&'a str, Binding>,
    shadowed: BTreeSet<&'a str>,
    read_assignments: BTreeMap<&'a str, usize>,
    result: PythonEnv,
    function: Option<&'a str>,
}

impl<'a> Reader<'a> {
    fn text(&self, node: Node<'_>) -> &'a str {
        &self.input[node.byte_range()]
    }

    fn statement(&mut self, statement: Node<'_>) -> Result<(), PythonParseError> {
        match statement.kind() {
            "import_statement" | "import_from_statement" => self.import(statement)?,
            "function_definition" if self.function.is_none() => self.read_function(statement)?,
            "if_statement" => {
                if !self.read_guarded(statement)? {
                    self.opaque(statement)?;
                }
            }
            "class_definition" => {
                if let Some(class) = self.settings_class(statement)? {
                    let name = statement
                        .child_by_field_name("name")
                        .ok_or(PythonParseError::Syntax)?;
                    self.shadow(self.text(name));
                    self.result.settings.push(class);
                } else {
                    self.opaque(statement)?;
                }
            }
            "expression_statement" => {
                if let Some(expression) = statement.named_child(0) {
                    if expression.kind() == "assignment" {
                        let before = self.result.reads.len();
                        if let Some(value) = expression.child_by_field_name("right") {
                            self.read_expression(value)?;
                        }
                        if let Some(target) = expression
                            .child_by_field_name("left")
                            .filter(|target| target.kind() == "identifier")
                        {
                            let target = self.text(target);
                            self.shadow(target);
                            if self.result.reads.len() > before {
                                self.read_assignments.insert(target, before);
                            }
                        } else {
                            self.opaque(expression)?;
                        }
                    } else {
                        self.read_expression(expression)?;
                    }
                }
            }
            "comment" | "pass_statement" => {}
            _ => self.opaque(statement)?,
        }
        Ok(())
    }

    fn opaque(&mut self, statement: Node<'_>) -> Result<(), PythonParseError> {
        self.result.coverage_gaps.push(self.span(statement)?);
        self.shadowed.extend(["int", "bool"]);
        self.aliases.clear();
        self.read_assignments.clear();
        Ok(())
    }

    fn direct_guarded_call(&self, root: Node<'_>) -> Result<Option<PythonEnv>, PythonParseError> {
        // An immediate zero-argument call has no intervening module code that can
        // change the function binding. Check the complete supported body before proving reachability.
        let module = statements(root);
        let [definition, invocation] = module.as_slice() else {
            return Ok(None);
        };
        let Some(name) = definition.child_by_field_name("name") else {
            return Ok(None);
        };
        let Some(call) = invocation.named_child(0) else {
            return Ok(None);
        };
        if definition.kind() != "function_definition"
            || definition.child_by_field_name("return_type").is_some()
            || !empty_arguments(*definition, "parameters")
            || invocation.kind() != "expression_statement"
            || call.kind() != "call"
            || !empty_arguments(call, "arguments")
            || call.child_by_field_name("function").is_none_or(|callee| {
                callee.kind() != "identifier" || self.text(callee) != self.text(name)
            })
        {
            return Ok(None);
        }
        let Some(body) = definition.child_by_field_name("body") else {
            return Ok(None);
        };
        let body = statements(body);
        let [import, assignment, branch, fallback] = body.as_slice() else {
            return Ok(None);
        };
        if !self.is_os_import(*import)
            || assignment.kind() != "expression_statement"
            || assignment
                .named_child(0)
                .is_none_or(|node| node.kind() != "assignment" || node.named_child_count() != 2)
            || branch.kind() != "if_statement"
            || branch.child_by_field_name("alternative").is_some()
            || fallback.kind() != "return_statement"
            || fallback.named_child(0).is_none_or(|node| {
                !matches!(
                    self.literal(node),
                    ConfigValue::Known { .. } | ConfigValue::Null {}
                )
            })
        {
            return Ok(None);
        }
        let Some(consequence) = branch.child_by_field_name("consequence") else {
            return Ok(None);
        };
        let returns = statements(consequence);
        let [returned] = returns.as_slice() else {
            return Ok(None);
        };
        if returned.kind() != "return_statement"
            || returned
                .named_child(0)
                .is_none_or(|node| node.kind() != "subscript" || node.named_child_count() != 2)
        {
            return Ok(None);
        }
        let mut local = self.function_reader(self.text(name));
        local.statement(*import)?;
        local.statement(*assignment)?;
        if !matches!(local.result.reads.as_slice(), [read] if read.kind != PythonReadKind::EnvironSubscript
            && read.key.is_some() && read.cast.is_none() && matches!(read.default, ConfigValue::Known { .. } | ConfigValue::Null {}))
            || !local.read_guarded_branch(*branch, true)?
            || !matches!(local.result.reads.as_slice(), [_, read] if read.kind == PythonReadKind::EnvironSubscript
                && read.key.is_some() && read.guard.is_some())
            || !local.result.coverage_gaps.is_empty()
        {
            return Ok(None);
        }
        Ok(Some(local.result))
    }

    fn is_os_import(&self, statement: Node<'_>) -> bool {
        statement.kind() == "import_statement"
            && statement.named_child_count() == 1
            && statement.child_by_field_name("name").is_some_and(|module| {
                self.text(module.child_by_field_name("name").unwrap_or(module)) == "os"
            })
    }

    fn function_reader(&self, name: &'a str) -> Reader<'a> {
        Reader {
            input: self.input,
            path: self.path,
            aliases: BTreeMap::new(),
            shadowed: BTreeSet::from(["int", "bool"]),
            read_assignments: BTreeMap::new(),
            result: PythonEnv::default(),
            function: Some(name),
        }
    }

    fn read_function(&mut self, statement: Node<'_>) -> Result<(), PythonParseError> {
        let name = statement
            .child_by_field_name("name")
            .ok_or(PythonParseError::Syntax)?;
        let name = self.text(name);
        let body = statement
            .child_by_field_name("body")
            .ok_or(PythonParseError::Syntax)?;
        self.shadow(name);
        // A function's global bindings can change before it runs.
        let mut local = self.function_reader(name);
        let mut cursor = body.walk();
        let mut pending = vec![body];
        while let Some(node) = pending.pop() {
            if matches!(node.kind(), "global_statement" | "nonlocal_statement") {
                self.result.coverage_gaps.push(self.span(statement)?);
                return Ok(());
            }
            pending.extend(node.named_children(&mut cursor));
        }
        for item in body.named_children(&mut body.walk()) {
            if item.kind() == "return_statement" {
                if let Some(expression) = item.named_child(0) {
                    let before = local.result.reads.len();
                    local.read_expression(expression)?;
                    if local.result.reads.len() == before && expression.kind() == "call" {
                        local.result.coverage_gaps.push(local.span(item)?);
                    }
                }
                break;
            }
            local.statement(item)?;
        }
        self.result.reads.extend(local.result.reads);
        self.result.coverage_gaps.extend(local.result.coverage_gaps);
        Ok(())
    }

    fn import(&mut self, statement: Node<'_>) -> Result<(), PythonParseError> {
        let module = statement
            .child_by_field_name("module_name")
            .map(|name| self.text(name));
        if statement
            .named_children(&mut statement.walk())
            .any(|child| child.kind() == "wildcard_import")
        {
            return self.opaque(statement);
        }
        for imported in statement.children_by_field_name("name", &mut statement.walk()) {
            let original = self.text(imported.child_by_field_name("name").unwrap_or(imported));
            let alias = imported.child_by_field_name("alias").map_or_else(
                || original.split('.').next().unwrap_or(original),
                |node| self.text(node),
            );
            self.shadow(alias);
            let binding = match (module, original) {
                (None, "os") => Some(Binding::Os),
                (Some("os"), "getenv") => Some(Binding::Getenv),
                (Some("os"), "environ") => Some(Binding::Environ),
                (Some("pydantic_settings"), "BaseSettings") => Some(Binding::BaseSettings),
                (Some("pydantic_settings"), "SettingsConfigDict") => {
                    Some(Binding::SettingsConfigDict)
                }
                (Some("pydantic"), "Field") => Some(Binding::Field),
                (Some("pydantic"), "AliasChoices") => Some(Binding::AliasChoices),
                _ => None,
            };
            if let Some(binding) = binding {
                self.aliases.insert(alias, binding);
            }
        }
        Ok(())
    }

    fn shadow(&mut self, name: &'a str) {
        self.aliases.remove(name);
        self.shadowed.insert(name);
        self.read_assignments.remove(name);
    }

    fn read_guarded(&mut self, statement: Node<'_>) -> Result<bool, PythonParseError> {
        self.read_guarded_branch(statement, false)
    }

    fn read_guarded_branch(
        &mut self,
        statement: Node<'_>,
        terminal_return: bool,
    ) -> Result<bool, PythonParseError> {
        let Some(condition) = statement.child_by_field_name("condition") else {
            return Ok(false);
        };
        let (condition, truthy) = if condition.kind() == "not_operator" {
            let Some(inner) = condition.child_by_field_name("argument") else {
                return Ok(false);
            };
            (inner, false)
        } else {
            (condition, true)
        };
        let Some(read) = self
            .read_assignments
            .get(self.text(condition))
            .and_then(|index| self.result.reads.get(*index))
        else {
            return Ok(false);
        };
        let Some(key) = read.key.clone() else {
            return Ok(false);
        };
        let guard = PythonGuard {
            condition_key: key,
            condition_source: read.source.clone(),
            condition_cast: read.cast,
            truthy,
        };
        let Some(consequence) = statement.child_by_field_name("consequence") else {
            return Ok(false);
        };
        let Some(then_branch) = self.simple_branch(consequence, terminal_return) else {
            return Ok(false);
        };
        let else_branch = match statement.child_by_field_name("alternative") {
            None => Vec::new(),
            Some(alternative) if alternative.kind() == "else_clause" => {
                let Some(body) = alternative.child_by_field_name("body") else {
                    return Ok(false);
                };
                let Some(branch) = self.simple_branch(body, false) else {
                    return Ok(false);
                };
                branch
            }
            _ => return Ok(false),
        };
        let mut written = BTreeSet::new();
        for (truthy, branch) in [(truthy, then_branch), (!truthy, else_branch)] {
            let before = self.result.reads.len();
            for (target, expression) in branch {
                self.read_expression(expression)?;
                written.extend(target);
            }
            for read in &mut self.result.reads[before..] {
                read.guard = Some(PythonGuard {
                    truthy,
                    ..guard.clone()
                });
            }
        }
        for name in written {
            self.shadow(name);
        }
        Ok(true)
    }

    fn simple_branch<'tree>(
        &self,
        block: Node<'tree>,
        terminal_return: bool,
    ) -> Option<Vec<(Option<&'a str>, Node<'tree>)>> {
        let mut entries = Vec::new();
        for statement in block.named_children(&mut block.walk()) {
            match statement.kind() {
                "comment" | "pass_statement" => continue,
                "return_statement" if terminal_return => {
                    entries.push((None, statement.named_child(0)?));
                    break;
                }
                "expression_statement" => {}
                _ => return None,
            }
            let expr = statement.named_child(0)?;
            if expr.kind() == "assignment" {
                let target = expr.child_by_field_name("left")?;
                let name = self.text(target);
                if target.kind() != "identifier"
                    || self.aliases.contains_key(name)
                    || ["int", "bool"].contains(&name)
                {
                    return None;
                }
                entries.push((Some(name), expr.child_by_field_name("right")?));
            } else if expr.kind() == "call" {
                entries.push((None, expr));
            } else {
                return None;
            }
        }
        Some(entries)
    }

    fn binding(&self, node: Node<'_>) -> Option<Binding> {
        if node.kind() == "identifier" {
            return self.aliases.get(self.text(node)).copied();
        }
        if node.kind() != "attribute" {
            return None;
        }
        let rhs = self.text(node.child_by_field_name("attribute")?);
        let lhs = node.child_by_field_name("object")?;
        // The supported attribute chain has at most two segments.
        if lhs.kind() == "attribute"
            && lhs
                .child_by_field_name("object")
                .is_none_or(|base| base.kind() != "identifier")
        {
            return None;
        }
        match (self.binding(lhs)?, rhs) {
            (Binding::Os, "getenv") => Some(Binding::Getenv),
            (Binding::Os, "environ") => Some(Binding::Environ),
            (Binding::Environ, "get") => Some(Binding::EnvironGet),
            _ => None,
        }
    }

    fn read_expression(&mut self, expression: Node<'_>) -> Result<(), PythonParseError> {
        let mut node = expression;
        let mut cast = None;
        if node.kind() == "call"
            && let (Some(callee), Some(arguments)) = (
                node.child_by_field_name("function"),
                node.child_by_field_name("arguments"),
            )
            && callee.kind() == "identifier"
            && !self.shadowed.contains(self.text(callee))
            && arguments.named_child_count() == 1
        {
            cast = match self.text(callee) {
                "int" => Some(PythonCast::Int),
                "bool" => Some(PythonCast::Bool),
                _ => None,
            };
            if cast.is_some() {
                node = arguments.named_child(0).ok_or(PythonParseError::Syntax)?;
            }
        }
        let read = match node.kind() {
            "call" => self.call(node),
            "subscript" => {
                let object = node.child_by_field_name("value");
                if object.and_then(|node| self.binding(node)) == Some(Binding::Environ) {
                    Some((
                        PythonReadKind::EnvironSubscript,
                        node.child_by_field_name("subscript"),
                        None,
                    ))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((kind, key, default)) = read {
            let key = key
                .and_then(|node| self.literal_string(node))
                .map(str::to_owned);
            let default = if let Some(name) = key.as_deref() {
                if looks_sensitive(name) {
                    ConfigValue::Redacted {}
                } else if kind == PythonReadKind::EnvironSubscript {
                    ConfigValue::Missing {}
                } else {
                    default.map_or(ConfigValue::Null {}, |node| self.literal(node))
                }
            } else {
                unknown()
            };
            let source = self.span(node)?;
            self.result.reads.push(PythonRead {
                key,
                kind,
                default,
                cast,
                source,
                guard: None,
                function: self.function.map(str::to_owned),
            });
        }
        Ok(())
    }

    fn call<'tree>(
        &self,
        node: Node<'tree>,
    ) -> Option<(PythonReadKind, Option<Node<'tree>>, Option<Node<'tree>>)> {
        let callee = node.child_by_field_name("function")?;
        let kind = match self.binding(callee)? {
            Binding::Getenv => PythonReadKind::Getenv,
            Binding::EnvironGet => PythonReadKind::EnvironGet,
            _ => return None,
        };
        let arguments = node.child_by_field_name("arguments")?;
        let mut cursor = arguments.walk();
        let mut operands = arguments
            .named_children(&mut cursor)
            .filter(|node| node.kind() != "comment");
        let key = operands.next();
        let default = operands.next();
        if operands.next().is_some()
            || [key, default].into_iter().flatten().any(|node| {
                matches!(
                    node.kind(),
                    "keyword_argument" | "list_splat" | "dictionary_splat"
                )
            })
        {
            return Some((kind, None, None));
        }
        Some((kind, key, default))
    }

    fn literal_string(&self, node: Node<'_>) -> Option<&'a str> {
        if node.kind() != "string" {
            return None;
        }
        let text = self.text(node);
        let quote @ ('\'' | '"') = text.chars().next()? else {
            return None;
        };
        let inner = text.get(1..)?.strip_suffix(quote)?;
        (!inner.contains(['\'', '"', '\\', '\n', '\r', '\0'])).then_some(inner)
    }

    fn literal(&self, node: Node<'_>) -> ConfigValue {
        let scalar = match node.kind() {
            "string" => self
                .literal_string(node)
                .map(|value| Scalar::String(value.to_owned())),
            "integer" | "unary_operator" => self.decimal_literal(node).map(Scalar::Integer),
            "true" => Some(Scalar::Boolean(true)),
            "false" => Some(Scalar::Boolean(false)),
            "none" => return ConfigValue::Null {},
            _ => None,
        };
        scalar.map_or_else(unknown, |value| ConfigValue::Known { value })
    }

    fn decimal_literal(&self, node: Node<'_>) -> Option<i64> {
        let (sign, digits) = if node.kind() == "integer" {
            ("", self.text(node))
        } else {
            let operator = self.text(node.child_by_field_name("operator")?);
            let argument = node.child_by_field_name("argument")?;
            if !matches!(operator, "+" | "-") || argument.kind() != "integer" {
                return None;
            }
            (operator, self.text(argument))
        };
        if sign.is_empty() && !digits.contains('_') {
            return digits.parse().ok();
        }
        format!("{sign}{}", digits.replace('_', "")).parse().ok()
    }

    fn span(&self, node: Node<'_>) -> Result<SourceSpan, PythonParseError> {
        let position = node.start_position();
        let row_start = node.start_byte() - position.column;
        let column = self.input[row_start..node.start_byte()].chars().count();
        SourceSpan::new(
            self.path.as_str(),
            node.start_byte() as u64,
            node.end_byte() as u64,
            (position.row + 1) as u32,
            (column + 1) as u32,
        )
        .map_err(|_| PythonParseError::Parser)
    }
}

fn statements(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk())
        .filter(|child| child.kind() != "comment")
        .collect()
}

fn empty_arguments(node: Node<'_>, field: &str) -> bool {
    node.child_by_field_name(field)
        .is_some_and(|arguments| arguments.named_child_count() == 0)
}

fn unknown() -> ConfigValue {
    ConfigValue::Unknown {
        reason: UnknownReason::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_proven_direct_call_marks_a_guarded_return_reachable() {
        let path = RelativePath::new("app.py").unwrap();
        let function = "def read():\n    import os as scope\n    enabled = scope.getenv('FLAG', 'on')\n    if enabled:\n        return scope.environ['VALUE']\n    return None\n";
        let (document, reachable) =
            parse_python_env_with_calls(&format!("{function}read()\n"), &path, 1024).unwrap();
        let returned = &document.reads[1];
        assert_eq!(returned.function.as_deref(), Some("read"));
        assert_eq!(returned.guard.as_ref().unwrap().condition_key, "FLAG");
        assert_eq!(reachable, BTreeSet::from([returned.source.bytes().start]));

        for source in [
            function.to_owned(),
            format!("@decorator\n{function}read()\n"),
            format!("{function}read = changed\nread()\n"),
            format!("{function}read(probe())\n"),
            format!("{function}read()\n").replace("'FLAG', 'on'", "'FLAG', compute_default()"),
        ] {
            assert!(
                parse_python_env_with_calls(&source, &path, 1024)
                    .unwrap()
                    .1
                    .is_empty()
            );
        }
    }
}
