use crate::scenario::{ScenarioDraft, ScenarioDraftDocument, valid_profiles};
use crate::{CommandResult, load_rules, load_scenario, read_input, studio_http};
use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    response::Response,
};
use clap::Args;
use confsequence_core::{
    AnalysisReport, CoverageEvidence, DomainBook, DriftPolicy, RelativePath, RepairRequest, Rule,
    RuleBook, Scenario, SearchBudget, WorkspaceScan, apply_repair, coverage,
    diff_git_with_rules_until, find_counterexamples_until, preview_repair_until, sarif_report,
    scan_demo, scan_workspace_until,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::Write,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const JOB_DEADLINE: Duration = Duration::from_secs(25);
const MAX_ACTIVE_JOBS: usize = 2;
const DEMO_DOMAIN: &[u8] = include_bytes!("../embedded/fixtures/demo/witness.domain.json");

macro_rules! benchmark {
    ($id:literal, $en:literal, $zh:literal) => {
        (
            $id,
            $en,
            $zh,
            include_bytes!(concat!("../embedded/benchmarks/raw/", $id, ".json")),
        )
    };
}

const BENCHMARKS: &[(&str, &str, &str, &[u8])] = &[
    benchmark!(
        "windows-x64-20261128",
        "E08 · Windows baseline",
        "E08 · Windows 基準"
    ),
    benchmark!(
        "compose-native-windows-20261128",
        "E01 · Native Windows Compose",
        "E01 · Windows 原生 Compose"
    ),
    benchmark!(
        "compose-native-macos-20261128",
        "E01 · Native macOS Compose",
        "E01 · macOS 原生 Compose"
    ),
    benchmark!(
        "multi-rule-holdout-windows-20261128-host-uncertainty",
        "E02 · Multi-rule holdout",
        "E02 · 多規則保留集"
    ),
    benchmark!(
        "compose-cw004-holdout-windows-20261128-nested-validation",
        "E02 · CW004 holdout disagreement",
        "E02 · CW004 保留集分歧"
    ),
    benchmark!(
        "drift-holdout-windows-20261128",
        "E02 · CW008 scoped drift",
        "E02 · CW008 跨作用域漂移"
    ),
    benchmark!(
        "coverage-holdout-windows-20261128",
        "E02 · CW010 runtime coverage",
        "E02 · CW010 實際測試涵蓋率"
    ),
    benchmark!(
        "settings-source-holdout-windows-20261128-verified",
        "E02 · CW002 typed settings sources",
        "E02 · CW002 型別化設定來源"
    ),
    benchmark!(
        "semantic-diff-linux-20261128",
        "E03 · Semantic diff",
        "E03 · 語意差異"
    ),
    benchmark!(
        "solver-predicate-smt-windows-20261128",
        "E04 · Predicate SMT comparison",
        "E04 · 述詞 SMT 對照"
    ),
    benchmark!(
        "witness-selection-windows-20261128",
        "E05 · Witness selection",
        "E05 · 反例選擇"
    ),
    benchmark!(
        "repair-baseline-windows-wsl-20261128",
        "E06 · Repair baseline comparison",
        "E06 · 修復基線對照"
    ),
    benchmark!(
        "repair-replay-windows-wsl-20261128",
        "E06 · Docker repair replay",
        "E06 · Docker 修復重播"
    ),
    benchmark!(
        "solver-ablation-windows-20261128-verified",
        "E07 · Solver ablation",
        "E07 · 求解器消融實驗"
    ),
    benchmark!(
        "dependency-density-windows-20261128-hosted-binary",
        "E08 · Windows dependency density",
        "E08 · Windows 依賴密度"
    ),
    benchmark!(
        "dependency-density-linux-20261128",
        "E08 · Ubuntu dependency density",
        "E08 · Ubuntu 依賴密度"
    ),
    benchmark!(
        "parser-mutation-windows-20261128",
        "E09 · Parser mutations",
        "E09 · 解析器變異測試"
    ),
    benchmark!(
        "parser-mutation-hosted-macos-intel-20261128",
        "E09 · Intel Mac parser mutations",
        "E09 · Intel Mac 解析器變異"
    ),
    benchmark!(
        "archive-quickstart-sdk-hosted-windows-20261128",
        "E10 · Windows archive quickstart",
        "E10 · Windows 封存檔快速驗收"
    ),
    benchmark!(
        "archive-quickstart-sdk-hosted-linux-20261128",
        "E10 · Ubuntu archive quickstart",
        "E10 · Ubuntu 封存檔快速驗收"
    ),
    benchmark!(
        "archive-quickstart-sdk-hosted-macos-20261128",
        "E10 · Apple Silicon archive quickstart",
        "E10 · Apple Silicon 封存檔快速驗收"
    ),
    benchmark!(
        "archive-quickstart-sdk-hosted-macos-intel-20261128",
        "E10 · Intel Mac archive quickstart",
        "E10 · Intel Mac 封存檔快速驗收"
    ),
    benchmark!(
        "archive-quickstart-sdk-linux-isolated-20261128",
        "E10 · Ubuntu offline SDK quickstart",
        "E10 · Ubuntu 離線 SDK 快速驗收"
    ),
];

#[derive(Args)]
pub(crate) struct StudioArgs {
    #[arg(long, default_value_t = 0)]
    port: u16,
    #[arg(long)]
    root: Option<PathBuf>,
    #[arg(long, requires = "root")]
    scenario: Option<PathBuf>,
    #[arg(long, requires = "root")]
    rules: Option<PathBuf>,
    #[arg(long, requires = "rules")]
    domain: Option<PathBuf>,
    #[arg(long, requires = "root")]
    observations: Option<PathBuf>,
    #[arg(long, requires_all = ["root", "drift_policy"])]
    compare_scenario: Option<PathBuf>,
    #[arg(long, requires = "compare_scenario")]
    drift_policy: Option<PathBuf>,
    #[arg(long, requires = "domain")]
    allow_repair_apply: bool,
    #[arg(long)]
    allow_demo_replay: bool,
    #[arg(long, requires = "allow_demo_replay")]
    wsl_distro: Option<String>,
}

struct Studio {
    host: String,
    origin: String,
    token: String,
    root: Option<PathBuf>,
    scenario: Scenario,
    rules: Vec<Rule>,
    domain: Option<DomainBook>,
    observations: Option<CoverageEvidence>,
    comparison: Option<(Scenario, DriftPolicy)>,
    allow_repair_apply: bool,
    allow_demo_replay: bool,
    wsl_distro: Option<String>,
    store: Mutex<Store>,
}

#[derive(Default)]
struct Store {
    sequence: u64,
    running: usize,
    jobs: BTreeMap<u64, Job>,
    analyses: BTreeMap<u64, Arc<StoredAnalysis>>,
}

struct StoredAnalysis {
    scan: WorkspaceScan,
    source: AnalysisSource,
}

enum AnalysisSource {
    LaunchScenario,
    SeparateScenario,
}

struct Job {
    started: Instant,
    deadline: Duration,
    cancel: Arc<AtomicBool>,
    status: JobStatus,
}

enum JobStatus {
    Running,
    Cancelling,
    Cancelled,
    TimedOut,
    Failed,
    Complete(Arc<Value>),
}

enum Completed {
    Analysis(Arc<StoredAnalysis>),
    Json(Value),
}

impl Completed {
    fn analysis(scan: WorkspaceScan, source: AnalysisSource) -> Self {
        Self::Analysis(Arc::new(StoredAnalysis { scan, source }))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Target {
    Demo,
    Local,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScanInput {
    workspace: Target,
    profiles: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareInput {
    draft: Option<ScenarioDraft>,
    base_draft: Option<ScenarioDraft>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiffInput {
    base: String,
    head: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WitnessInput {
    workspace: Target,
    rule_id: Option<String>,
    #[serde(default)]
    all_rules: bool,
    max_results: Option<usize>,
    timeout: Option<u64>,
    domain: Option<DomainBook>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepairInput {
    rule_id: String,
    allowed: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyInput {
    rule_id: String,
    allowed: Vec<String>,
    candidate: String,
    confirmed: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    confirmed: bool,
}

pub(crate) fn run(args: StudioArgs, output: &mut impl Write) -> CommandResult {
    let scenario = load_scenario(args.scenario.as_deref())?;
    let rules = load_rules(args.rules.as_deref())?;
    let observations = args
        .observations
        .as_ref()
        .map(|file| CoverageEvidence::parse_json(&read_input(file)?))
        .transpose()?;
    let comparison = args
        .compare_scenario
        .as_deref()
        .zip(args.drift_policy.as_ref())
        .map(|(scenario, policy)| {
            Ok::<_, &'static str>((
                load_scenario(Some(scenario))?,
                DriftPolicy::parse_json(&read_input(policy)?)?,
            ))
        })
        .transpose()?;
    let domain = args
        .domain
        .as_ref()
        .map(|path| {
            DomainBook::parse_json(&read_input(path)?).map_err(|_| "Invalid finite domain.")
        })
        .transpose()?;
    let root = args
        .root
        .map(|path| path.canonicalize())
        .transpose()
        .map_err(|_| "Cannot open the selected workspace.")?;
    if root.as_ref().is_some_and(|root| !root.is_dir()) {
        return Err("The selected workspace must be a directory.");
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, args.port))
        .map_err(|_| "Cannot bind Studio to loopback.")?;
    let host = listener
        .local_addr()
        .map_err(|_| "Cannot identify the loopback address.")?
        .to_string();
    let origin = format!("http://{host}");
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot create a Studio session.")?;
    let mut token = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(token, "{byte:02x}");
    }
    let studio = Arc::new(Studio {
        host,
        origin,
        token,
        root,
        scenario,
        rules,
        domain,
        observations,
        comparison,
        allow_repair_apply: args.allow_repair_apply,
        allow_demo_replay: args.allow_demo_replay,
        wsl_distro: args.wsl_distro,
        store: Mutex::new(Store::default()),
    });
    writeln!(output, "{}/#session={}", studio.origin, studio.token)
        .map_err(|_| "Cannot print the Studio address.")?;
    output
        .flush()
        .map_err(|_| "Cannot flush the Studio address.")?;
    let router = Router::new().fallback(serve).with_state(studio);
    studio_http::run(listener, router).map_err(|_| "Studio's HTTP listener stopped.")?;
    Ok(0)
}

async fn serve(State(studio): State<Arc<Studio>>, request: Request) -> Response {
    let Ok(request) = studio_http::read(request).await else {
        return studio_http::reply(400, "text/plain", "Invalid request.");
    };
    if request.header("host") != Some(&studio.host)
        || request
            .header("origin")
            .is_some_and(|origin| origin != studio.origin)
        || request.header("sec-fetch-site") == Some("cross-site")
    {
        return studio_http::reply(403, "text/plain", "Origin refused.");
    }
    if request.method == "GET" {
        let content = match request.route.as_str() {
            "/" => Some((
                "text/html; charset=utf-8",
                include_bytes!("../embedded/apps/studio/index.html").as_slice(),
            )),
            "/studio.css" => Some((
                "text/css; charset=utf-8",
                include_bytes!("../embedded/apps/studio/studio.css").as_slice(),
            )),
            "/studio.js" => Some((
                "application/javascript; charset=utf-8",
                include_bytes!("../embedded/apps/studio/generated/studio.bundle.js").as_slice(),
            )),
            _ => None,
        };
        if let Some((kind, content)) = content {
            return studio_http::reply(200, kind, content);
        }
    }
    if !authorized(request.header("authorization"), &studio.token) {
        return respond(401, &json!({"error":"Session required"}));
    }
    if request.method == "POST" && request.header("content-type") != Some("application/json") {
        return respond(400, &json!({"error":"JSON body required"}));
    }
    if request.method == "GET"
        && let Some(id) = request.route.strip_prefix("/api/v1/benchmark-receipts/")
        && let Some((_, _, _, record)) = BENCHMARKS
            .iter()
            .find(|(candidate, _, _, _)| *candidate == id)
    {
        return respond_json(200, Bytes::from_static(record));
    }
    let (status, result) = route(&studio, &request);
    respond(status, &result)
}

fn authorized(header: Option<&str>, token: &str) -> bool {
    let Some(provided) = header.and_then(|header| header.strip_prefix("Bearer ")) else {
        return false;
    };
    provided.len() == token.len()
        && provided
            .bytes()
            .zip(token.bytes())
            .fold(0, |difference, (left, right)| difference | (left ^ right))
            == 0
}

fn respond(status: u16, result: &Value) -> Response {
    match serde_json::to_vec(result) {
        Ok(bytes) => respond_json(status, bytes.into()),
        Err(_) => studio_http::reply(500, "application/json", r#"{"error":"Output unavailable"}"#),
    }
}

fn respond_json(status: u16, bytes: Bytes) -> Response {
    if bytes.len() <= 8 * 1024 * 1024 {
        studio_http::reply(status, "application/json", bytes)
    } else {
        studio_http::reply(
            413,
            "application/json",
            r#"{"error":"Output exceeds limit"}"#,
        )
    }
}

fn route(studio: &Arc<Studio>, request: &studio_http::Request) -> (u16, Value) {
    let Some(path) = request.route.strip_prefix("/api/v1/") else {
        return missing();
    };
    match (request.method.as_str(), path) {
        ("GET", "health") => (200, json!({"ok":true,"version":env!("CARGO_PKG_VERSION")})),
        ("GET", "capabilities") => (
            200,
            json!({
                "demo":true,"workspace":studio.root.is_some(),"diff":studio.root.is_some(),
                "witnesses":!studio.rules.is_empty(),"repairs":studio.domain.is_some(),
                "witness_default_domain":studio.domain.is_some(),
                "scenario_comparison":studio.comparison.is_some(),
                "comparison_base":studio.comparison.as_ref().map(|(_, policy)| policy.scenario_ids().0),
                "comparison_head":studio.comparison.as_ref().map(|(_, policy)| policy.scenario_ids().1),
                "repair_apply":studio.allow_repair_apply,
                "demo_replay":studio.allow_demo_replay,
                "launch_scan_limits":studio.scenario.limits,
                "active_job_limit":MAX_ACTIVE_JOBS,
                "job_deadline_seconds":JOB_DEADLINE.as_secs(),
            }),
        ),
        ("GET", "benchmarks") => match serde_json::from_str(include_str!(
            "../embedded/benchmarks/raw/windows-x64-20261128.json"
        )) {
            Ok(record) => (200, record),
            Err(_) => unavailable(),
        },
        ("GET", "benchmark-receipts") => (
            200,
            json!(
                BENCHMARKS
                    .iter()
                    .map(|(id, en, zh, _)| { json!({"id":id,"label_en":en,"label_zh":zh}) })
                    .collect::<Vec<_>>()
            ),
        ),
        ("GET", "documentation") => (
            200,
            json!({
                "support_markdown":include_str!("../embedded/docs/semantics/SUPPORT.md"),
                "security_markdown":include_str!("../embedded/SECURITY.md"),
            }),
        ),
        ("GET", "domains/demo") => match serde_json::from_slice(DEMO_DOMAIN) {
            Ok(document) => (200, document),
            Err(_) => unavailable(),
        },
        ("GET", "scenario-drafts/template") if studio.root.is_some() => {
            (200, json!(ScenarioDraft::from_base(&studio.scenario)))
        }
        ("POST", "scenario-drafts/document") if studio.root.is_some() => {
            match serde_json::from_slice::<ScenarioDraftDocument>(&request.body) {
                Ok(document)
                    if document
                        .draft
                        .clone()
                        .into_scenario(&studio.scenario)
                        .is_ok() =>
                {
                    (200, json!(document))
                }
                _ => (400, json!({"error":"Invalid scenario draft document"})),
            }
        }
        ("POST", "scenario-drafts") if studio.root.is_some() => {
            submit::<ScenarioDraft>(studio, &request.body, |studio, draft, stop| {
                let scenario = draft.into_scenario(&studio.scenario).map_err(|_| ())?;
                studio
                    .analyze_local(&scenario, stop)
                    .map(|scan| Completed::analysis(scan, AnalysisSource::SeparateScenario))
            })
        }
        ("POST", "analyses") => {
            submit::<ScanInput>(studio, &request.body, |studio, input, stop| {
                if let Some(profiles) = input.profiles {
                    if !matches!(input.workspace, Target::Local) || !valid_profiles(&profiles) {
                        return Err(());
                    }
                    let mut scenario = studio.scenario.clone();
                    scenario.profiles = profiles;
                    studio
                        .analyze_local(&scenario, stop)
                        .map(|scan| Completed::analysis(scan, AnalysisSource::SeparateScenario))
                } else {
                    let source = match input.workspace {
                        Target::Demo => AnalysisSource::SeparateScenario,
                        Target::Local => AnalysisSource::LaunchScenario,
                    };
                    studio
                        .analysis(input.workspace, stop)
                        .map(|scan| Completed::analysis(scan, source))
                }
            })
        }
        ("POST", "scenario-comparison") => {
            submit::<CompareInput>(studio, &request.body, |studio, input, stop| {
                let (configured_head, policy) = studio.comparison.as_ref().ok_or(())?;
                let materialize =
                    |draft: ScenarioDraft| draft.into_scenario(&studio.scenario).map_err(|_| ());
                let base = input.base_draft.map(materialize).transpose()?;
                let head = input.draft.map(materialize).transpose()?;
                let base = base.as_ref().unwrap_or(&studio.scenario);
                let head = head.as_ref().unwrap_or(configured_head);
                if (base.id.as_str(), head.id.as_str()) != policy.scenario_ids() {
                    return Err(());
                }
                let before = studio.analyze_local(base, stop)?;
                let after = studio.analyze_local(head, stop)?;
                let compared = policy.evaluate(&before, &after).map_err(|_| ())?;
                serde_json::to_value(compared)
                    .map(Completed::Json)
                    .map_err(|_| ())
            })
        }
        ("POST", "diff") => submit::<DiffInput>(studio, &request.body, |studio, input, stop| {
            let root = studio.root.as_ref().ok_or(())?;
            let diff = diff_git_with_rules_until(
                root,
                &input.base,
                &input.head,
                &studio.scenario,
                &studio.rules,
                stop,
            )
            .map_err(|_| ())?;
            serde_json::to_value(diff)
                .map(Completed::Json)
                .map_err(|_| ())
        }),
        ("POST", "witnesses") => {
            submit::<WitnessInput>(studio, &request.body, |studio, input, stop| {
                studio.witness(input, stop).map(Completed::Json)
            })
        }
        ("POST", "repairs") => {
            submit::<RepairInput>(studio, &request.body, |studio, input, stop| {
                let root = studio.root.as_ref().ok_or(())?;
                let domain = studio.domain.as_ref().ok_or(())?;
                let allowed = input
                    .allowed
                    .into_iter()
                    .map(RelativePath::new)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| ())?;
                let plan = preview_repair_until(
                    root,
                    &studio.scenario,
                    RepairRequest {
                        rules: &studio.rules,
                        rule_id: &input.rule_id,
                        domain,
                        allowed: &allowed,
                        max_candidates: 3,
                    },
                    stop,
                )
                .map_err(|_| ())?;
                serde_json::to_value(plan)
                    .map(Completed::Json)
                    .map_err(|_| ())
            })
        }
        ("POST", "repairs/apply") => apply_candidate(studio, &request.body),
        ("POST", "session-cache/clear") => clear_cache(studio, &request.body),
        ("POST", "replay") if studio.allow_demo_replay => submit_limit::<Confirmation>(
            studio,
            &request.body,
            Duration::from_secs(140),
            |studio, input, _| {
                if !input.confirmed {
                    return Err(());
                }
                crate::replay::demo_receipt(studio.wsl_distro.as_deref())
                    .map(Completed::Json)
                    .map_err(|_| ())
            },
        ),
        (verb, path) if path.starts_with("jobs/") => {
            let id = path
                .strip_prefix("jobs/")
                .and_then(|id| id.parse::<u64>().ok());
            id.map_or_else(missing, |id| job_status(studio, verb, id))
        }
        ("GET", path) if path.starts_with("analyses/") => get_analysis(studio, path),
        _ => missing(),
    }
}

fn clear_cache(studio: &Studio, body: &[u8]) -> (u16, Value) {
    let Ok(input) = serde_json::from_slice::<Confirmation>(body) else {
        return (400, json!({"error":"Invalid cache clear request"}));
    };
    if !input.confirmed {
        return (403, json!({"error":"Explicit confirmation is required"}));
    }
    let Ok(mut store) = studio.store.lock() else {
        return unavailable();
    };
    if store.running > 0 {
        return (
            409,
            json!({"error":"Wait for active jobs before clearing the session cache"}),
        );
    }
    let cleared = json!({"analyses":store.analyses.len(),"jobs":store.jobs.len()});
    store.analyses.clear();
    store.jobs.clear();
    (200, cleared)
}

fn apply_candidate(studio: &Studio, body: &[u8]) -> (u16, Value) {
    if !studio.allow_repair_apply {
        return (403, json!({"error":"Studio writes are disabled"}));
    }
    let Ok(input) = serde_json::from_slice::<ApplyInput>(body) else {
        return (400, json!({"error":"Invalid repair selection"}));
    };
    if !input.confirmed {
        return (403, json!({"error":"Explicit confirmation is required"}));
    }
    let (Some(root), Some(domain)) = (&studio.root, &studio.domain) else {
        return unavailable();
    };
    let Ok(allowed) = input
        .allowed
        .into_iter()
        .map(RelativePath::new)
        .collect::<Result<Vec<_>, _>>()
    else {
        return (400, json!({"error":"Invalid allowed path"}));
    };
    let request = RepairRequest {
        rules: &studio.rules,
        rule_id: &input.rule_id,
        domain,
        allowed: &allowed,
        max_candidates: 3,
    };
    match apply_repair(root, &studio.scenario, request, &input.candidate) {
        Ok(receipt) => (200, json!(receipt)),
        Err(confsequence_core::RepairError::Stale) => {
            (409, json!({"error":"The repair preview is stale"}))
        }
        Err(_) => (
            400,
            json!({"error":"The selected repair could not be safely applied"}),
        ),
    }
}

impl Studio {
    fn analysis(&self, target: Target, stop: &dyn Fn() -> bool) -> Result<WorkspaceScan, ()> {
        match target {
            Target::Demo => scan_demo().map_err(|_| ()),
            Target::Local => self.analyze_local(&self.scenario, stop),
        }
    }

    fn analyze_local(
        &self,
        scenario: &Scenario,
        stop: &dyn Fn() -> bool,
    ) -> Result<WorkspaceScan, ()> {
        let mut scan =
            scan_workspace_until(self.root.as_ref().ok_or(())?, scenario, stop).map_err(|_| ())?;
        if !self.rules.is_empty() {
            scan.add_rules(&self.rules).map_err(|_| ())?;
        }
        Ok(scan)
    }

    fn witness(&self, input: WitnessInput, stop: &dyn Fn() -> bool) -> Result<Value, ()> {
        let max_results = input.max_results.unwrap_or(1);
        let timeout = input.timeout.unwrap_or(3);
        if !(1..=10).contains(&max_results) || !(1..=15).contains(&timeout) {
            return Err(());
        }
        let budget = SearchBudget {
            max_results,
            max_nodes: 100_000,
            timeout: Duration::from_secs(timeout),
        };
        let (queries, scenario_id, analysis_id, synthetic) = match input.workspace {
            Target::Demo => {
                let domain = match input.domain {
                    Some(domain) => domain,
                    None => DomainBook::parse_json(DEMO_DOMAIN).map_err(|_| ())?,
                };
                let book = RuleBook::parse_json(include_bytes!(
                    "../embedded/fixtures/demo/witness.rules.json"
                ))
                .map_err(|_| ())?;
                let rule = book
                    .rules
                    .first()
                    .filter(|rule| input.rule_id.as_ref().is_none_or(|id| &rule.id == id))
                    .ok_or(())?;
                (
                    vec![find_counterexamples_until(
                        rule,
                        &domain,
                        &BTreeMap::new(),
                        budget,
                        stop,
                    )],
                    "synthetic-cache".to_owned(),
                    None,
                    true,
                )
            }
            Target::Local => {
                let domain = input.domain.as_ref().or(self.domain.as_ref()).ok_or(())?;
                let rules = self
                    .rules
                    .iter()
                    .filter(|rule| input.rule_id.as_ref().is_none_or(|id| &rule.id == id))
                    .take(if input.all_rules { self.rules.len() } else { 1 });
                let rules: Vec<_> = rules.collect();
                if rules.is_empty() {
                    return Err(());
                }
                let report = self.analysis(Target::Local, stop)?;
                let values = report
                    .values
                    .into_iter()
                    .map(|value| (value.key, value.value))
                    .collect();
                let started = Instant::now();
                let mut queries = Vec::with_capacity(rules.len());
                for rule in rules {
                    if stop() {
                        return Err(());
                    }
                    let remaining = SearchBudget {
                        timeout: budget.timeout.saturating_sub(started.elapsed()),
                        ..budget
                    };
                    queries.push(find_counterexamples_until(
                        rule, domain, &values, remaining, stop,
                    ));
                }
                (queries, report.scenario_id, Some(report.analysis_id), false)
            }
        };
        Ok(
            json!({"schema_version":"confsequence-witness/1","scenario_id":scenario_id,
            "analysis_id":analysis_id,"synthetic":synthetic,"queries":queries}),
        )
    }
}

fn submit<T: for<'de> Deserialize<'de> + Send + 'static>(
    studio: &Arc<Studio>,
    body: &[u8],
    work: impl FnOnce(&Studio, T, &dyn Fn() -> bool) -> Result<Completed, ()> + Send + 'static,
) -> (u16, Value) {
    submit_limit(studio, body, JOB_DEADLINE, work)
}

fn submit_limit<T: for<'de> Deserialize<'de> + Send + 'static>(
    studio: &Arc<Studio>,
    body: &[u8],
    deadline: Duration,
    work: impl FnOnce(&Studio, T, &dyn Fn() -> bool) -> Result<Completed, ()> + Send + 'static,
) -> (u16, Value) {
    let Ok(input) = serde_json::from_slice(body) else {
        return (400, json!({"error":"Invalid arguments"}));
    };
    let Ok(mut store) = studio.store.lock() else {
        return unavailable();
    };
    if store.running >= MAX_ACTIVE_JOBS {
        return (409, json!({"error":"Two analyses are already running"}));
    }
    if store.jobs.len() >= 12 {
        let Some(oldest) = store.jobs.iter().find_map(|(id, job)| {
            (!matches!(job.status, JobStatus::Running | JobStatus::Cancelling)).then_some(*id)
        }) else {
            return unavailable();
        };
        store.jobs.remove(&oldest);
    }
    store.sequence += 1;
    let id = store.sequence;
    store.running += 1;
    let started = Instant::now();
    let cancel = Arc::new(AtomicBool::new(false));
    store.jobs.insert(
        id,
        Job {
            started,
            deadline,
            cancel: Arc::clone(&cancel),
            status: JobStatus::Running,
        },
    );
    drop(store);
    let worker = Arc::clone(studio);
    if thread::Builder::new()
        .spawn(move || {
            let stop = || cancel.load(Ordering::Relaxed) || started.elapsed() >= deadline;
            let outcome = if stop() {
                Err(())
            } else {
                work(&worker, input, &stop)
            };
            finish(&worker, id, outcome);
        })
        .is_err()
    {
        finish(studio, id, Err(()));
        return unavailable();
    }
    (202, json!({"job_id":id}))
}

fn finish(studio: &Studio, id: u64, outcome: Result<Completed, ()>) {
    let Ok(mut store) = studio.store.lock() else {
        return;
    };
    store.running = store.running.saturating_sub(1);
    let Some(job) = store.jobs.get(&id) else {
        return;
    };
    let status = if matches!(job.status, JobStatus::Cancelling) {
        JobStatus::Cancelled
    } else if job.started.elapsed() >= job.deadline {
        JobStatus::TimedOut
    } else {
        match outcome {
            Ok(Completed::Analysis(analysis)) => {
                if store.analyses.len() == 6 {
                    store.analyses.pop_first();
                }
                store.analyses.insert(id, analysis);
                JobStatus::Complete(Arc::new(json!({"analysis_id":id})))
            }
            Ok(Completed::Json(value)) => JobStatus::Complete(Arc::new(value)),
            Err(()) => JobStatus::Failed,
        }
    };
    if let Some(job) = store.jobs.get_mut(&id) {
        job.status = status;
    }
}

fn job_status(studio: &Studio, verb: &str, id: u64) -> (u16, Value) {
    if !matches!(verb, "GET" | "DELETE") {
        return missing();
    }
    let Ok(mut store) = studio.store.lock() else {
        return unavailable();
    };
    let Some(job) = store.jobs.get_mut(&id) else {
        return missing();
    };
    if matches!(job.status, JobStatus::Running) {
        if job.started.elapsed() >= job.deadline {
            return (200, json!({"status":"timeout"}));
        }
        if verb == "DELETE" {
            job.cancel.store(true, Ordering::Relaxed);
            job.status = JobStatus::Cancelling;
        }
    }
    let result = match &job.status {
        JobStatus::Running => json!({"status":"running"}),
        JobStatus::Cancelling => json!({"status":"cancelling"}),
        JobStatus::Complete(result) => json!({"status":"complete","result":result.as_ref()}),
        JobStatus::Cancelled => json!({"status":"cancelled"}),
        JobStatus::TimedOut => json!({"status":"timeout"}),
        JobStatus::Failed => {
            json!({"status":"failed","error":"The selected input could not be analyzed"})
        }
    };
    (200, result)
}

fn get_analysis(studio: &Studio, path: &str) -> (u16, Value) {
    let Some(path) = path.strip_prefix("analyses/") else {
        return missing();
    };
    let (id, view) = path.split_once('/').unwrap_or((path, ""));
    let Ok(id) = id.parse::<u64>() else {
        return missing();
    };
    let Ok(store) = studio.store.lock() else {
        return unavailable();
    };
    let Some(analysis) = store.analyses.get(&id).cloned() else {
        return missing();
    };
    drop(store);
    let scan = &analysis.scan;
    let content = match view {
        "" => serde_json::to_value(scan),
        "explain" => Ok(json!({"analysis_id":scan.analysis_id,"values":scan.values})),
        "graph" => {
            let Ok(graph) = scan.dependency_graph() else {
                return unavailable();
            };
            Ok(
                json!({"analysis_id":scan.analysis_id,"edges":scan.dependencies,"cycles":graph.cycles()}),
            )
        }
        "findings" => Ok(json!({"analysis_id":scan.analysis_id,"findings":scan.findings})),
        "coverage" => serde_json::to_value(coverage(scan)).and_then(|mut result| {
            if matches!(analysis.source, AnalysisSource::LaunchScenario)
                && let Some(check) = studio
                    .observations
                    .as_ref()
                    .and_then(|evidence| evidence.evaluate(scan).ok())
            {
                result["observed_test_coverage"] = json!(check.executed_combinations);
                result["observations"] = serde_json::to_value(check)?;
            }
            Ok(result)
        }),
        "reports" => serde_json::to_value(AnalysisReport::new(scan)),
        "reports/html" => Ok(json!({"content":AnalysisReport::new(scan).html()})),
        "reports/sarif" => Ok(json!({"content":serde_json::to_string_pretty(&sarif_report(
            scan.findings.iter().map(|finding| (finding, None)), &scan.issues,
        )).unwrap_or_default()})),
        _ => return missing(),
    };
    content.map_or_else(|_| unavailable(), |content| (200, content))
}

fn unavailable() -> (u16, Value) {
    (503, json!({"error":"Studio is unavailable"}))
}
fn missing() -> (u16, Value) {
    (404, json!({"error":"Unknown resource"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn cancellation_reaches_the_worker_before_releasing_its_slot() {
        let studio = Arc::new(Studio {
            host: String::new(),
            origin: String::new(),
            token: String::new(),
            root: None,
            scenario: Scenario::working_tree(),
            rules: Vec::new(),
            domain: None,
            observations: None,
            comparison: None,
            allow_repair_apply: false,
            allow_demo_replay: false,
            wsl_distro: None,
            store: Mutex::default(),
        });
        let limit = Duration::from_secs(5);
        let (ready, started) = mpsc::channel();
        let (observed, acknowledged) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let (code, response) = submit::<CompareInput>(&studio, b"{}", move |_, _, stop| {
            ready.send(()).map_err(|_| ())?;
            let start = Instant::now();
            while !stop() {
                if start.elapsed() >= limit {
                    return Err(());
                }
                thread::sleep(Duration::from_millis(1));
            }
            observed.send(()).map_err(|_| ())?;
            released.recv_timeout(limit).map_err(|_| ())?;
            Ok(Completed::Json(json!({"discard":true})))
        });
        assert_eq!(code, 202);
        let id = response["job_id"].as_u64().unwrap();
        started.recv_timeout(limit).unwrap();
        assert_eq!(job_status(&studio, "DELETE", id).1["status"], "cancelling");
        acknowledged.recv_timeout(limit).unwrap();
        assert_eq!(job_status(&studio, "GET", id).1["status"], "cancelling");
        assert_eq!(studio.store.lock().unwrap().running, 1);
        assert_eq!(clear_cache(&studio, br#"{"confirmed":true}"#).0, 409);
        release.send(()).unwrap();
        let start = Instant::now();
        loop {
            let (_, response) = job_status(&studio, "GET", id);
            if response["status"] == "cancelled" {
                assert!(response.get("result").is_none());
                assert_eq!(studio.store.lock().unwrap().running, 0);
                break;
            }
            assert!(start.elapsed() < limit, "worker did not finish");
            thread::sleep(Duration::from_millis(1));
        }
    }
}
