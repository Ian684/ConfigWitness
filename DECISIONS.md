# Decisions

The owner approved the MIT project license under the name Ian684 on 2026-11-29. The CLI and VS Code package include the same MIT text. The CLI package additionally includes an index and original notices for the locked Rust dependency set alongside the Studio bundle notice. Publication remains a separate owner decision.

## ADR-001 · 2026-11-28 · Keep the contract with the project

Use the working name and directory ConfigWitness. Copy the supplied contract byte for byte into the project root. A separate existing project in the parent workspace has its own contract. This establishes the source of truth and avoids duplicating or restarting any established application.

Four goals: innovation and depth are governed by the supplied acceptance criteria, token efficiency benefits from resumable local records, and the working name remains subject to release clearance.

## ADR-002 · 2026-11-28 · Keep the initial dependency direction simple

Use a core crate and a CLI crate with a locked dependency graph. Keep parsers as modules with typed outputs and source spans until separate packages have a concrete caller. Runtime parsing is independent of the Python and Compose reference tools. This keeps offline installation small while preserving semantic checks against independently maintained tools.

The scope, owner and name tuple defines key identity. Reject non-portable source paths and unsupported versions. Secret inputs are represented by a fieldless redaction state and unsupported interpolation or exhausted limits retain explicit state. Runtime paths, file contents and reference tools remain separate.

Four goals: innovation shares a single model across adapters; depth comes from stable identities and provenance; token efficiency benefits from simple crate boundaries; easier offline builds reduce installation friction. Reassess crate boundaries when a real integration requires a separate distribution.

## ADR-003 · 2026-11-28 · Pin the installed Compose reference build

Switch the Compose target from the initial 2.39.4 planning pin to 2.40.3 before collecting differential results. The Windows host cannot resolve GitHub and the existing Ubuntu-D host cannot connect to GitHub over TCP. Ubuntu-D already supplies package build `2.40.3+ds1-0ubuntu1~24.04.1`. The harness asserts the exact build string for its WSL mode and the exact upstream version for native mode. Keep evidence for those builds separate. No package or service installation is needed to render the synthetic Compose fixtures.

Four goals: depth gains runnable independent checks, token efficiency benefits from reusing a local tool, offline product design stays intact, and innovation is unaffected. Re-run the full fixture suite whenever the pin changes.

## ADR-004 · 2026-11-28 · Keep source evidence while recomputing affected keys

The core resolves acyclic expression graphs in dependency order. The incremental resolver recomputes the union of old and new dependent closures. Cycles and exhausted budgets fall back to a bounded full pass with explicit unknown states. The workspace adapter emits fully scoped keys and source evidence. The CLI builds its report from a bounded full scan. Working-tree reads use a directory capability with no-follow operations. The analysis ID hashes the serialized redacted report.

## ADR-005 · 2026-11-28 · Compare immutable commit objects

Git comparison resolves revisions to commit IDs, reads Git tree and blob objects, and applies the same static adapters to both inventories. Git is resolved from an absolute host PATH entry outside the repository, with cleared environment variables and local-only protocol settings. Syntax evidence and semantic changes are distinct output fields. Source line movement does not change semantic comparisons. Changes near a masked candidate can make its effective value comparison inconclusive.

## ADR-006 · 2026-11-28 · Verify finite witnesses separately

The bounded Rust search evaluates partial assignments with three-valued logic and uses positive weights to prune the worst retained costs. An independent evaluator checks assumptions, guard, invariant and domain membership on every emitted assignment. A single-result projection fixes variables absent from the invariant, its guard and all assumptions at their lowest-cost domain value, then validates the extended witness. Multiple results use full search to retain alternative assignments.

## ADR-007 · 2026-11-28 · Require explicit local runtime boundaries

The browser server binds IPv4 loopback, uses an operating-system-generated session token, and checks Host and Origin before any API response. Its outputs reuse the core analysis. Browser writes and the fixed synthetic replay require separate launch flags and explicit action confirmation. Apply rechecks the chosen candidate and retains an exclusive backup of a plain sample dotenv file.

## ADR-008 · 2026-11-28 · Declare cross-layer assumptions in scenarios

Host and image environment sources enter the analysis as selected metadata. A process-to-service binding is an explicit assumption with a source span. A scenario comparison names the expected key pairs and allowed differences. Coverage counts come from explicit case outcomes. Unsupported adapters, omitted observations and masked values retain uncertainty.

## ADR-009 · 2026-11-28 · Wait for Studio jobs to stop before releasing capacity

The job controller shares a cancellation signal and deadline with read-only workers. File collection, analysis, Git snapshot iteration, solver search and repair previews check the signal at bounded work boundaries. Studio discards a cancelled job's output and frees its slot when the worker returns. In-progress fixed-fixture Docker replay keeps its slot until its bounded cleanup completes.

## ADR-010 · 2026-11-28 · Keep draft analyses independent of launch observations

Studio copies the editable source selectors from the launch scenario. Preview runs inside the launch workspace with its scan limits and secret policy. It creates a separate analysis and holds the draft in the browser session. Only a scan of the launch scenario can receive the attached runtime observations. Drafts and profile overrides may share the same scenario ID while using different inputs.

Studio's downloadable draft contains the editable selectors. Reimport validates the version and paths before accepting the fields. Each preview uses the workspace and settings of its launch session.

Draft comparison uses the configured launch drift policy and requires its head scenario ID. The browser displays both sides' evidence from that comparison. The active analysis continues to drive source navigation for its own findings.

## ADR-011 · 2026-11-28 · Preserve Compose fallback dependencies

The Compose evaluator records whether each host lookup supplies a value or selects a fallback or alternative. A guard-only dependency stays reachable for impact analysis while CW004 evaluates direct references. A direct lookup takes precedence when the same key has both roles in one binding. The parser records the nested expressions evaluated in the selected scenario.

Required environment interpolations retain their source spans through Compose merging. A constraint edge records the validation performed on an overridden setting or an inactive profile. CW009 can recognize this use independently of the effective environment value.

Bare Compose environment declarations depend on host availability and emit a guard for the effective binding. Resolved port declarations retain the value and guard dependencies exercised by bounded interpolation. The port edge points to the rendered published binding when present and the target otherwise, with the original declaration span. The short form expands as a single string, so the edge represents the whole declaration. This change adds source evidence without changing the candidate scoring rule.

The dotenv adapter preserves the first required-input failure as a name and source span while keeping ordinary syntax errors and the public serialized result intact. Workspace diagnostics reuse the existing CW004 declaration and uncertainty policy. The frozen environment-file content suite keeps its original labels, blind receipts and prior post-fix receipts. The audit applies diagnostic marker redaction on actual failure, while valid literal values retain their text.

The prospective CW004 set froze its labels, runner and protocol together before measuring the already-packaged CLI. Its families are separate from the three previous CW004 manifests. Masked and undeclared inputs and the unsupported include boundary must preserve uncertainty. The historical scores and failures remain part of the record. On 2026-11-29, Ian684 approved the set frozen at `39611a4` as the V1.0 CW004 release criterion. The acceptance applies to CW004. Formal release remains a separate approval.

The CW009 release-1 blind set remains frozen at `a09a0c4`. The service dotenv adapter carries host provenance through the actual selected lookups and bounds work when copying earlier dependencies. Resolved profile selectors emit guard dependencies even when a service is inactive. The existing CW009 candidate rule reads these adapter edges. The pre-fix blind evidence and post-fix regression stay separate.

## ADR-012 · 2026-11-28 · Preserve rule identity when evidence moves

Typed rule findings keep the fingerprint derived from the rule and scoped keys. Workspace reports append the selected or contending input spans after evaluation. JSON, SARIF, Studio and editor integrations can display the evidence even if a definition moves between files.

## ADR-013 · 2026-11-28 · Keep proven cycles when guards may extend them

Cycle analysis compares strongly connected components from established edges and from all potentially active edges. A proven component retains its own finding and proof when unresolved edges extend it into a larger component. Evidence is grouped by outgoing key and stays in scan order.

## ADR-014 · 2026-11-28 · Preserve frozen-label disagreements in evaluation

The Compose CW004 holdout commits the named families and labels before execution. The evaluator retains unexpected reference results as an incomplete outcome. Scores for agreed cases remain available alongside the total case count and error IDs. Source span verification uses file bytes so native line endings do not move the evidence.

The CW010 holdout uses an independent unittest run to record entry, success, assertion failure, exception and skip. Receipt completeness controls whether a missing event can support a proven gap. Synthetic log offsets are calculated from the bytes written to disk. Binary scores exclude inconclusive labels, which retain their exact diagnostic and evidence checks.

VS Code applies a rule book explicitly configured for each trusted workspace folder to scans and Git comparisons. Both the requested path and its resolved target must stay within that workspace.

Only confirmed absence skips an allowlisted optional Compose env file. The working-tree check uses bounded no-follow metadata inside the workspace. Git checks the tracked tree and its ancestor entries. Blocked, ignored, oversized and unallowlisted files remain unavailable to the model.

Axum handles Studio routing on the loopback listener. The HTTP/1 connection layer preserves bounded concurrency, header deadlines and size limits. The application enforces same-origin and session-token checks, a bounded JSON body, and no-store responses independently of the transport.

## ADR-015 · 2026-11-28 · Reuse the previous downstream dependency index

Incremental updates visit downstream users in both the previous and current indices. The cache publishes the new index only after successful resolution. Comparing records in their existing order avoids grouping when the key sequence matches. The grouped comparison remains available for changes to the sequence. Paired benchmark receipts verify exact results and show the workload-dependent timing tradeoff.

## ADR-016 · 2026-11-28 · Run ablations outside the production interfaces

The report experiment projects synthetic model inputs or report evidence. Pruning and verifier variants compile from a temporary Git archive with exact checked substitutions. The solver experiment tests one deliberately incomplete projection against an independent witness check. The shipped CLI has no switch to skip validation.

## ADR-017 · 2026-11-28 · Verify IDE providers in the native editor

The extension host opens the Compose fixture with its real editor language association and invokes the public hover and definition commands. The runner uses a disposable user profile and workspace copy so save-triggered tests can edit values without changing repository fixtures or editor settings.

The same harness drives command prompts through the isolated workbench renderer and uses VS Code's simple file dialog. Git history and domain files are synthetic. Assertions use parsed editor output and compare source bytes before and after preview. The harness requires no test hooks in the shipped extension.

## ADR-018 · 2026-11-28 · Materialize Studio drafts against an explicit base

The CLI and Studio share the versioned draft parser and overlay rules. A draft carries editable selectors. Materialization inherits paths, platform, limits and policy from the selected base scenario. The workspace is still selected by the subsequent scan command. Conversion reads the draft and optional base and prints scenario JSON, so every existing scenario consumer can reuse the output.

In Studio, each comparison draft independently overlays the launch scenario. The drift policy supplies both expected IDs. The editor holds an imported base separately from the editable head, and switching to the launch base clears the previous comparison result.

## ADR-019 · 2026-11-28 · Preview source evidence from the current analysis

Config Explorer builds its file tree from the scan's bounded file inventory. The preview groups the already-redacted definitions by original position and lists coverage issues for that file. No source browsing endpoint or additional disk access is required. The file filter uses the full relative path so equal filenames in different folders stay separate.

## ADR-020 · 2026-11-28 · Resolve declared Pydantic string inputs in alias order

The settings adapter uses explicit process metadata for case-sensitive string settings in modeled POSIX scenarios. It chooses the first eligible alias and retains the field default as a lower-priority candidate. The selected definition points to the original metadata span. An undisclosed alias or a redacted alias that may be empty keeps downstream selection uncertain. The adapter reports a coverage gap when an explicit binding reaches a field outside this modeled subset.

Case-insensitive string settings use a per-process index of ASCII-folded metadata names. A unique spelling keeps its original key and source. Multiple spellings that fold to the same name produce an uncertain selection.

Typed overrides share alias selection and retain the same provenance. The scanner coerces only the bounded decimal and Boolean forms it can model. Inclusive integer bounds evaluate the resulting setting and retain both the rule and metadata sources. Other representations yield an explicit coverage issue.

## ADR-021 · 2026-11-28 · Keep the hosted Python reference version

Both GitHub Actions matrices use Ubuntu 24.04. The first release dry run reached Ubuntu 26.04 through `ubuntu-latest`, where Setup Python could not install the pinned Python 3.12.10. The official Python build manifest contains the pinned Linux x64 build for 24.04. Pinning the runner preserves the reference version used by the semantic oracles. Disable matrix fail-fast so a runner failure leaves independent results for the other platforms.

## ADR-022 · 2026-11-28 · Keep unobserved Compose service inputs unknown

The workspace scanner treats omitted host inputs as Unknown when evaluating Compose service `environment` values and the scenario does not use a sample dotenv snapshot. An explicit missing input still evaluates as unset. This preserves evidence for both outcomes demonstrated by the pinned Compose oracle while giving callers with complete snapshots the same standalone parser semantics. The scanner still reports an undisclosed required input at its source. Ports, profiles and env files require separate coverage for host uncertainty.

## ADR-023 · 2026-11-28 · Distinguish Compose operand validation from value selection

The pinned Compose reference validates nested operands even when the outer operator discards their values. The evaluator preserves these required inputs as graph constraints without treating them as flows to the selected value. Dockerfile substitutions keep their conditional operand evaluation. The frozen CW004 assessment retains the original profile label and records the reference disagreement alongside independent conformance results.

## ADR-024 · 2026-11-28 · Derive Compose env file coverage from resolution

Explicitly approved standard and raw env files can supply bindings with source locations. Unavailable, invalid and over-budget files produce coverage issues. Successfully resolved files have the same coverage status as the other supported service sources.

## ADR-025 · 2026-11-28 · Handle unresolved Compose ports independently

The workspace scanner uses partial host inputs for ports and service environment bindings. An undisclosed input leaves the affected port declaration unresolved and records a coverage issue. Other ports and service values remain available. Validate the other long-form fields before dropping the unresolved declaration so its required inputs still produce diagnostics. An explicitly missing input and a complete parser snapshot keep their normal Compose behavior.

## ADR-026 · 2026-11-28 · Bound uncertainty from structural Compose selections

Apply partial host inputs to profile and env-file selection. When a profile is unresolved, skip the affected service and keep the rest of the project. When an env-file path is unresolved, the order and contents of the selected files may change the final file-derived values. Keep explicit environment values and defer file-derived values for that service. Preserve required-input checks in sibling declarations.

## ADR-027 · 2026-11-28 · Keep global Dockerfile ARG defaults scoped

Evaluate single-name global arguments in declaration order and keep them separate from stage environments. A stage declaration without a default can consume a global value, while an explicit build argument and an existing stage argument keep their precedence. Both pinned builders verify in-stage consumption and ENV inheritance. BuildKit also verifies direct child-stage ARG inheritance, which differs from the classic builder. The scanner uses BuildKit's documented semantics for that case.

## ADR-028 · 2026-11-28 · Match exact Windows Pydantic aliases to canonical keys

CPython exposes uppercase Windows process keys. The pinned Pydantic Settings release looks up exact aliases against that snapshot when case sensitivity is enabled. Ignore unreachable lowercase and mixed-case ASCII aliases in that setting. Match reachable aliases to the original metadata spelling for provenance. Treat colliding metadata spellings as ambiguous.

## ADR-029 · 2026-11-28 · Pin Python decimal conversion to CPython's Unicode database

Normalize decimal digits from Unicode 15.0 and keep the CPython 3.12 default decimal digit limit. The IR uses signed 64-bit integers and represents out-of-range and invalid conversions as Unknown. Keep the decimal table in the Rust adapter so scans stay offline without a Python runtime. The Python differential suite discovers every non-ASCII decimal block from the pinned interpreter, exercises all its digits, and checks source evidence. Pydantic coercion keeps its separately verified grammar.

## ADR-030 · 2026-11-28 · Preserve exact Pydantic integer conversion

Trim outer whitespace and accept a decimal point followed by one or more ASCII zeros for the supported integer field subset. Convert the integer part directly so signed 64-bit boundaries do not lose precision. Bare Python integer casts keep the CPython grammar. Nonzero fractions, incomplete decimals and values outside the IR range remain Unknown.

## ADR-031 · 2026-11-28 · Serve benchmark receipts without re-encoding

Embed an explicit list of public synthetic benchmark receipts in the Studio binary. Resolve receipt IDs after the loopback session check and apply the normal response limit. Return the stored JSON bytes so decimal metrics and evidence hashes can be checked against the experiment ledger. The browser uses a parsed copy for display and the original content for export.

## ADR-032 · 2026-11-28 · Preserve explicit settings uncertainty above defaults

For literal unions of a supported scalar with `None`, apply the same environment coercion as the scalar and retain an explicit null default. If declared process input falls outside the supported model, carry an Unknown candidate at its environment precedence so the lower-priority default cannot be reported as the effective value.

## ADR-033 · 2026-11-28 · Keep integer wire values exact in Studio

The v1 schemas use decimal representations of the exact Rust i64 and u64 endpoints. In Studio, source-aware JSON parsing converts large integer tokens to BigInt, and JSON serialization emits the same integer token for the Rust API. A browser without exact JSON support reports the limit when it encounters such an integer. Report downloads use the server's JSON bytes. [ECMAScript JSON specification](https://tc39.es/ecma262/multipage/structured-data.html#sec-json-object)

## ADR-034 · 2026-11-28 · Migrate Studio panels through typed view boundaries

Use React and TypeScript for migrated panels while keeping the session and analysis requests shared during the transition. Commit updated props before a panel is attached and unmount analysis panels when the view or analysis leaves. Pass source evidence to the shared inspector through selection callbacks. Use the lossless JSON formatter in migrated value displays.

## ADR-035 · 2026-11-28 · Lay out directed graph edges with Dagre

Bundle the pinned Dagre client layout with the offline Studio. Use a directed multigraph so parallel source edges can keep independent routing. Keep canvas zoom and pan and the keyboard-accessible evidence table. Dagre 3.1.3 and its pinned Graphlib release carry identical MIT license files. The package notice is included in the generated client notice and ships in the development archive. [Dagre documentation](https://github.com/dagrejs/dagre/wiki)

## ADR-036 · 2026-11-29 · Use official, pinned VS Code packages for hosted tests

Verify each editor archive against its Microsoft SHA-256 before using it in a disposable runner. Locate the macOS binary from the signed application's bundle metadata. Use the official Ubuntu Debian package so the editor's Chromium sandbox is configured by the vendor package. Keep the fixture and editor profile isolated and reuse the same extension smoke test as local Windows.

## ADR-037 · 2026-11-29 · Keep prospective Windows settings evaluation separate

Bind the reference platform, CPython and Pydantic versions to the frozen manifest. Use the prior packaged CLI as the scanner and report each source-selection family separately. Keep the generated model bytes unchanged for the first blind run and the legacy suite. Some constituent mechanisms have prior single-axis conformance coverage.

## ADR-038 · Prove required returns in a bounded direct Python call

Require an immediate direct zero-argument invocation and validate the full supported function body without executing it. Store reachability evidence internally for the returned read while retaining its lexical function scope. Optional guard reads use their known defaults only when the input is explicitly missing. Retain the initial frozen failure and the subsequent known-case regressions.

## ADR-039 · 2026-11-30 · Rename ConfigWitness to Confsequence

The owner chose the name Confsequence after a registry check found another public repository named `configwitness` with a closely related purpose ([name check](docs/research/NAME_CHECK.md)). Crates, the executable, the VS Code extension, the SDK module, schemas, output schema versions, documents and workflows use the new name. Every input format still accepts its previous `configwitness-*/1` schema version as an alias, so frozen evaluators and saved drafts keep working. Historical receipts, frozen fixtures and evaluators, the recorded demo, TASKS, earlier ADRs and the verification history keep the old name because they record what ran. The project is not commercial, and the owner decided that no trademark search is needed.

## ADR-040 · 2026-11-30 · Expand YAML anchors in Compose and abstain CW009 on coverage gaps

The first [real-project evaluation](docs/REAL_PROJECTS.md) scanned 15 public projects. In 6 of them, the main Compose file was rejected as a whole, because of YAML anchors and merge keys, a plain decimal in `environment`, or dotted container names. CW009 then reported 74 variables as unused when the files that use them had not been modelled.

The Compose reader now expands anchors, aliases and merge keys with the precedence pinned Compose 2.40.3 applies, verified with `docker compose config`. Alias expansion is bounded to 100,000 nodes per document. The structural YAML parser still rejects aliases, because it reports spans.

A plain boolean or non-integer number makes only its binding Unknown. Container names follow Compose: not empty, no `=`, whitespace or control characters. CW009 abstains when any Compose file in the workspace has a read, parse, support or limit issue, and it does not report variables that Compose itself reads.
