use crate::{CommandResult, load_rules, load_scenario, read_input};
use clap::Args;
use confsequence_core::{
    DomainBook, KeyId, RelativePath, RepairRequest, Rule, RuleBook, Scenario, ScopeKind,
    SearchBudget, SliceDirection, WorkspaceScan, coverage, find_counterexamples, preview_repair,
    scan_demo, scan_workspace,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    time::Duration,
};

const PROTOCOL: &str = "2025-11-25";
const MESSAGE_LIMIT: usize = 64 * 1024;

#[derive(Args)]
pub(crate) struct McpArgs {
    #[arg(long)]
    root: Option<PathBuf>,
    #[arg(long, requires = "root")]
    scenario: Option<PathBuf>,
    #[arg(long, requires = "root")]
    rules: Option<PathBuf>,
    #[arg(long, requires = "rules")]
    domain: Option<PathBuf>,
}

struct Service {
    root: Option<PathBuf>,
    scenario: Scenario,
    rules: Vec<Rule>,
    domain: Option<DomainBook>,
    initialized: bool,
    ready: bool,
    analysis: Option<WorkspaceScan>,
    demo: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Select {
    name: String,
    scope: Option<ScopeKind>,
    owner: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scan {
    workspace: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Impact {
    key: KeyId,
    direction: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WitnessInput {
    rule_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepairInput {
    finding: String,
    allowed: Vec<String>,
}

pub(crate) fn run(args: McpArgs, output: &mut impl Write) -> CommandResult {
    let mut service = Service {
        root: args
            .root
            .map(|path| path.canonicalize())
            .transpose()
            .map_err(|_| "Cannot open the allowlisted workspace.")?,
        scenario: load_scenario(args.scenario.as_deref())?,
        rules: load_rules(args.rules.as_deref())?,
        domain: args
            .domain
            .as_deref()
            .map(|path| {
                DomainBook::parse_json(&read_input(path)?).map_err(|_| "Invalid finite domain.")
            })
            .transpose()?,
        analysis: None,
        initialized: false,
        ready: false,
        demo: false,
    };
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    loop {
        let read = std::io::Read::by_ref(&mut input)
            .take((MESSAGE_LIMIT + 1) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| "Cannot read MCP input.")?;
        if read == 0 {
            break;
        }
        if line.len() > MESSAGE_LIMIT {
            return Err("MCP request exceeded the input limit.");
        }
        let response = match serde_json::from_slice::<Value>(&line) {
            Ok(message) => service.respond(&message),
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
        };
        line.clear();
        if let Some(response) = response {
            let mut encoded =
                serde_json::to_vec(&response).map_err(|_| "Cannot encode MCP response.")?;
            if encoded.len() > 2 * 1024 * 1024 {
                encoded = serde_json::to_vec(&error(
                    &response["id"],
                    -32603,
                    "MCP output exceeded the limit.",
                ))
                .map_err(|_| "Cannot encode MCP error.")?;
            }
            output
                .write_all(&encoded)
                .and_then(|()| output.write_all(b"\n"))
                .and_then(|()| output.flush())
                .map_err(|_| "Cannot write MCP response.")?;
        }
    }
    Ok(0)
}

impl Service {
    fn respond(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id");
        let method = message.get("method").and_then(Value::as_str);
        if message["jsonrpc"] != "2.0"
            || method.is_none()
            || id.is_some_and(|id| !id.is_string() && !id.is_i64())
        {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        let method = method.unwrap_or_default();
        let Some(id) = id else {
            if method == "notifications/initialized" && self.initialized {
                self.ready = true;
            }
            return None;
        };
        let result = match method {
            "ping" => json!({}),
            "initialize"
                if !self.initialized && message["params"]["protocolVersion"].is_string() =>
            {
                self.initialized = true;
                json!({
                    "protocolVersion":PROTOCOL,
                    "capabilities":{"tools":{"listChanged":false}},
                    "serverInfo":{"name":"Confsequence","version":env!("CARGO_PKG_VERSION")},
                })
            }
            "initialize" => return Some(error(id, -32602, "Invalid initialization")),
            _ if !self.ready => return Some(error(id, -32002, "Initialize the session first")),
            "tools/list" => json!({"tools":tools()}),
            "tools/call" => {
                let params = &message["params"];
                let Some(name) = params["name"].as_str() else {
                    return Some(error(id, -32602, "Tool name required"));
                };
                if !NAMES.contains(&name) {
                    return Some(error(id, -32602, "Unknown tool"));
                }
                match self.call(
                    name,
                    params
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                ) {
                    Ok(value) => {
                        json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value})
                    }
                    Err(message) => {
                        json!({"isError":true,"content":[{"type":"text","text":message}]})
                    }
                }
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }

    fn call(&mut self, name: &str, arguments: Value) -> Result<Value, &'static str> {
        match name {
            "scan_config" => {
                let input: Scan = decode(arguments)?;
                let demo = match input.workspace.as_deref().unwrap_or("demo") {
                    "demo" => true,
                    "local" => false,
                    _ => return Err("Select demo or the allowlisted local workspace."),
                };
                let mut scan = if demo {
                    scan_demo()
                } else {
                    scan_workspace(
                        self.root
                            .as_ref()
                            .ok_or("No local workspace is allowlisted.")?,
                        &self.scenario,
                    )
                }
                .map_err(|_| "Cannot analyze the selected workspace.")?;
                if !demo && !self.rules.is_empty() {
                    scan.add_rules(&self.rules)
                        .map_err(|_| "Cannot evaluate rules.")?;
                }
                let result = json!({"analysis_id":scan.analysis_id,"scenario_id":scan.scenario_id,
                    "coverage":coverage(&scan),"findings":scan.findings.len()});
                self.analysis = Some(scan);
                self.demo = demo;
                Ok(result)
            }
            "explain_key" => {
                let query: Select = decode(arguments)?;
                let analysis = self.scan()?;
                let matches: Vec<_> = analysis
                    .values
                    .iter()
                    .filter(|value| {
                        value.key.name == query.name
                            && query.scope.is_none_or(|scope| value.key.scope == scope)
                            && query
                                .owner
                                .as_ref()
                                .is_none_or(|owner| value.key.owner == *owner)
                    })
                    .collect();
                let upstream: Vec<_> = analysis
                    .dependencies
                    .iter()
                    .filter(|edge| matches.iter().any(|value| value.key == edge.to))
                    .collect();
                Ok(
                    json!({"analysis_id":analysis.analysis_id,"matches":matches,"upstream":upstream}),
                )
            }
            "get_impact" => {
                let input: Impact = decode(arguments)?;
                let analysis = self.scan()?;
                let direction = match input.direction.as_deref().unwrap_or("forward") {
                    "forward" => SliceDirection::Forward,
                    "backward" => SliceDirection::Backward,
                    _ => return Err("Invalid slice direction."),
                };
                let slice = analysis
                    .dependency_graph()
                    .and_then(|graph| graph.slice(&input.key, direction))
                    .map_err(|_| "Cannot resolve the selected key.")?;
                Ok(json!({"analysis_id":analysis.analysis_id,"slice":slice}))
            }
            "get_findings" => {
                if arguments
                    .as_object()
                    .is_none_or(|object| !object.is_empty())
                {
                    return Err("No arguments are accepted.");
                }
                let analysis = self.scan()?;
                Ok(json!({"analysis_id":analysis.analysis_id,"findings":analysis.findings}))
            }
            "get_witness" => self.witness(decode(arguments)?),
            "preview_repair" => {
                let input: RepairInput = decode(arguments)?;
                if self.demo {
                    return Err("Select the allowlisted local workspace first.");
                }
                self.scan()?;
                let domain = self
                    .domain
                    .as_ref()
                    .ok_or("No finite domain was configured.")?;
                let allowed = input
                    .allowed
                    .into_iter()
                    .map(RelativePath::new)
                    .collect::<Result<Vec<_>, _>>()?;
                let plan = preview_repair(
                    self.root
                        .as_ref()
                        .ok_or("No local workspace is allowlisted.")?,
                    &self.scenario,
                    RepairRequest {
                        rules: &self.rules,
                        rule_id: &input.finding,
                        domain,
                        allowed: &allowed,
                        max_candidates: 3,
                    },
                )
                .map_err(|_| "Cannot preview the requested repair.")?;
                serde_json::to_value(plan).map_err(|_| "Cannot encode repair preview.")
            }
            _ => Err("Unknown tool."),
        }
    }

    fn scan(&self) -> Result<&WorkspaceScan, &'static str> {
        self.analysis.as_ref().ok_or("Run scan_config first.")
    }

    fn witness(&self, input: WitnessInput) -> Result<Value, &'static str> {
        let analysis = self.scan()?;
        let budget = SearchBudget {
            max_results: 1,
            max_nodes: 100_000,
            timeout: Duration::from_secs(3),
        };
        let result = if self.demo {
            let rules = RuleBook::parse_json(include_bytes!(
                "../embedded/fixtures/demo/witness.rules.json"
            ))
            .map_err(|_| "Demo unavailable.")?;
            let domain = DomainBook::parse_json(include_bytes!(
                "../embedded/fixtures/demo/witness.domain.json"
            ))
            .map_err(|_| "Demo unavailable.")?;
            let rule = rule(&rules.rules, input.rule_id.as_deref())?;
            find_counterexamples(rule, &domain, &BTreeMap::new(), budget)
        } else {
            let domain = self
                .domain
                .as_ref()
                .ok_or("No finite domain was configured.")?;
            let rule = rule(&self.rules, input.rule_id.as_deref())?;
            let values = analysis
                .values
                .iter()
                .map(|value| (value.key.clone(), value.value.clone()))
                .collect();
            find_counterexamples(rule, domain, &values, budget)
        };
        serde_json::to_value(result).map_err(|_| "Cannot encode witness.")
    }
}

fn rule<'a>(rules: &'a [Rule], id: Option<&str>) -> Result<&'a Rule, &'static str> {
    rules
        .iter()
        .find(|rule| id.is_none_or(|id| rule.id == id))
        .ok_or("No matching rule.")
}

fn decode<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, &'static str> {
    serde_json::from_value(value).map_err(|_| "Invalid tool arguments.")
}

const NAMES: &[&str] = &[
    "scan_config",
    "explain_key",
    "get_impact",
    "get_findings",
    "get_witness",
    "preview_repair",
];

fn tools() -> Vec<Value> {
    let schemas = [
        (
            "Select a built-in demo or an allowlisted local workspace.",
            json!({"workspace":{"enum":["demo","local"]}}),
            json!([]),
        ),
        (
            "Read a scoped value, its candidates, and incoming edges.",
            json!({"name":{"type":"string"},"scope":{"type":"string"},"owner":{"type":"string"}}),
            json!(["name"]),
        ),
        (
            "Trace a forward or backward dependency slice.",
            json!({"key":{"type":"object","properties":{"scope":{"type":"string"},"owner":{"type":"string"},"name":{"type":"string"}},"required":["scope","owner","name"]},"direction":{"enum":["forward","backward"]}}),
            json!(["key"]),
        ),
        (
            "Read the most recent redacted findings.",
            json!({}),
            json!([]),
        ),
        (
            "Search a finite configured domain for a verified witness.",
            json!({"rule_id":{"type":"string"}}),
            json!([]),
        ),
        (
            "Return a verified repair preview without writing files.",
            json!({"finding":{"type":"string"},"allowed":{"type":"array","items":{"type":"string"}}}),
            json!(["finding", "allowed"]),
        ),
    ];
    NAMES.iter().zip(schemas).map(|(name,(description,properties,required))| json!({
        "name":name,"description":description,
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false},
    })).collect()
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
