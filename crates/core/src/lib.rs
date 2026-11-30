//! Versioned, source-aware configuration data.
mod compose;
mod compose_yaml;
mod dependency_graph;
mod dockerfile;
mod dotenv;
mod environment;
mod git_snapshot;
mod junit;
mod location;
mod model;
mod model_resolution;
mod python;
mod repair;
mod repair_apply;
mod report;
mod resolver;
mod rules;
mod sarif;
mod scenario_checks;
mod semantic_diff;
mod solver;
mod structural;
mod witness_validation;
mod workspace;
mod workspace_findings;
mod workspace_scan;

pub use compose::{ComposeInterpolationError, interpolate_compose};
pub use compose_yaml::{
    ComposeBinding, ComposeDocument, ComposeEnvFile, ComposePort, ComposeService, ComposeYamlError,
    ContainerEnvironment, parse_compose_files, parse_compose_yaml, resolve_container_environment,
};
pub use dependency_graph::{
    DependencyEdge, DependencyGraph, DependencyKind, GraphError, ImpactNode, ImpactSlice,
    LinkGuard, SliceDirection,
};
pub use dockerfile::{DockerEnv, DockerEnvBinding, DockerfileError, parse_dockerfile_env};
pub use dotenv::{DotenvBinding, DotenvDocument, parse_compose_dotenv, parse_python_dotenv};
pub use git_snapshot::{GitDiffError, SyntaxChange};
pub use junit::JunitSummary;
pub use location::{RelativePath, SourceSpan};
pub use model::*;
pub use model_resolution::{
    Expression, IncrementalResolver, ModelDefinition, ModelResolution, Predicate, UpdateStats,
    resolve_model,
};
pub use python::{
    PythonCast, PythonEnv, PythonGuard, PythonParseError, PythonRead, PythonReadKind,
    PythonSettingsClass, PythonSettingsField, parse_python_env,
};
pub use repair::{
    RepairCandidate, RepairCost, RepairError, RepairReport, RepairRequest, RepairStatus,
    preview_repair, preview_repair_until,
};
pub use repair_apply::{AppliedRepair, apply_repair};
pub use report::{
    AnalysisReport, Coverage, ValueCoverage, coverage, key_label, scope_label, value_label,
    wire_name,
};
pub use resolver::{
    CandidateStatus, PrecedenceRules, Resolution, ResolutionCandidate, ResolverError,
    resolve_definitions,
};
pub use rules::{
    Comparison, DiagnosticStatus, Finding, Rule, RuleBook, RuleCode, RuleError, RuleExpr,
    RuleValue, RuleVersion, ScalarType, Severity, Truth, evaluate_rules,
};
pub use sarif::sarif_report;
pub use scenario_checks::{
    CoverageCheck, CoverageEvidence, DriftPolicy, Observation, ObservationOutcome,
    ScenarioComparison,
};
pub use semantic_diff::{
    ConstraintChange, EffectiveChange, FindingChange, FindingTransition, KeyChange, SemanticDiff,
    diff_git, diff_git_with_rules, diff_git_with_rules_until,
};
pub use solver::{
    Assignment, DomainBook, DomainError, DomainVersion, FiniteVariable, SearchBudget, SearchReason,
    SearchReport, SearchStatus, SearchStrategy, Witness, find_counterexamples,
    find_counterexamples_until, find_counterexamples_with_strategy, verify_witness,
};
pub use structural::{
    StructuralDocument, StructuralError, StructuralFormat, StructuralKind, StructuralNode,
    StructuralPath, parse_structure,
};
pub use workspace::{
    WorkspaceError, WorkspaceFileKind, WorkspaceIssue, WorkspaceIssueKind, read_control_file,
};
pub use workspace_scan::{
    WorkspaceFileSummary, WorkspaceScan, scan_demo, scan_workspace, scan_workspace_until,
    validate_scenario,
};
