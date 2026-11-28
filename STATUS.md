
# Status

Project root: E:/Codex/ConfigWitness. The project contract is the byte-for-byte copy of the supplied ConfigWitness specification.

Last verified acceptance slice: CW-P6-01 synthetic repair and runtime replay. A throwaway Git repository produced a new CW006, the verified witness and patch both had cost 2, Git validated the patch, the preview preserved the workspace, and apply preserved an identical backup. Docker Engine 29.1.3 independently reproduced the failure and accepted the repaired case. See `benchmarks/raw/repair-replay-windows-wsl-20261128.json`.

The Windows gate `python scripts/check.py` exited 0 with 65 tests, strict Clippy, and schema validation. Ubuntu-D x86-64 passed 66 Rust tests and native offline build and install smoke, including a disconnected archive run. VS Code 1.148.0 loaded the VSIX and displayed a real CW002 diagnostic. Studio API smoke and browser observations covered demo, sources, graph, semantic diff, witness, coverage, repair preview and report navigation. API tests verified opt-in apply, stale refusal and fixed-fixture Docker replay.

The P4 additions read explicit host/process and image environment metadata, analyze allowed Compose env files, and trace declared container-to-Python links. Explicit policies exercise CW008 and CW010. The Windows timing baseline has five repetitions per case. The independent solver oracle matched 96 queries. Focused CW001 detection metrics cover eight supported and three unknown-input or unknown-adapter fixtures.

Development archives are in `dist/` beside `SHA256SUMS`. Both extracted executables ran doctor, demo and witness search. The packaged Windows executable's benchmark records approximately 17.9 ms for 1k settings and 95.9 ms for 10k. Each case has five repetitions.

Studio now uses cooperative cancellation for workspace scans, scenario comparisons, Git comparisons, finite-domain search and repair preview. On Windows, the current gate passed 68 Rust tests, strict Clippy and schema validation. Both loopback Studio tests passed with the pinned Docker replay enabled after the engine became available.

The automated Edge smoke passed across all ten Studio views. It exercised an invalid Git revision, a real Git diff, evidence navigation, a read-only repair preview, replay receipt import, and SARIF download. The downloaded SARIF matched the CLI on the same fixture.

Studio scenario drafts can now copy the launch scenario and preview edits to profiles, Compose paths and environment or image metadata. The updated native gate passed 68 Rust tests on Windows and 69 on Ubuntu-D with Rust 1.100.0. Edge and the loopback tests passed. The tests also verify that equal scenario IDs do not carry launch runtime observations into a draft or profile override.

Studio can download and reimport the editable draft as versioned JSON. The Edge round trip and API checks passed, including unknown version and out-of-workspace path rejection.

With a launch drift policy, Studio can compare an edited draft against the launch scenario. The browser opened a CW008 finding and displayed the source span. The API confirmed that an explicitly allowed override produced no finding.

The Counterexample Lab accepts editable finite-domain JSON for demo and local searches. The Edge smoke constrained the demo domain and obtained UNSAT. The API checked the original demo still produced SAT and used a custom domain against a local rule without a launch domain. The current gate passed 68 Rust tests on Windows and 69 on Ubuntu-D, strict Clippy and schema validation on Windows, and both loopback API tests with Docker replay.

The CW002 differential suite passed ten cases against pinned Pydantic Settings on Windows. Eight supported cases cover type errors and inclusive bounds. Two unsupported behaviors produce an explicit coverage gap.

CW004 now keeps Compose fallback and alternative inputs in the graph without reporting them as missing direct references. The pinned Compose suite passed 18 cases, including eight CW004 comparisons for absence, empty input, defaults, nested substitutions and undeclared input.

Five CW003 cases matched the pinned Compose oracle for an explicit empty override, ordered environment files, Compose layers, independent services and an unavailable file. Comparable overrides are informational candidates with source spans.

Failed required Compose interpolation now produces a source-backed CW004. Explicit missing or invalid empty inputs are proven in the model. An undeclared input stays inconclusive. The fourth case verifies that the non-colon operator accepts an empty value. The Compose and Pydantic rule suites passed 37 tests together, and the Windows gate and ten-view Edge smoke passed.

CW009 now recognizes required inputs evaluated before Compose overrides and profile filtering. Both pinned Compose replay cases passed. The truly unused sample setting remains a candidate with its source span.

Declared rules now include the selected or contending configuration sources in JSON and SARIF. Four CW005 comparisons verified a matching port, a host-only mapping change, an internal mismatch, and undisclosed input. Moving a definition updated the evidence and preserved the finding identity. The Compose and Pydantic suites passed 43 tests together, and the Windows gate and Edge smoke passed.

Nine new CW006 and CW007 controls cover active and inactive features, known and undisclosed inputs, and container ports versus host mappings. Together the pinned Compose and Pydantic suites passed 52 tests. Native Linux passed 70 Rust tests and the Studio API passed both tests with Docker replay.

Six CW008 and CW010 controls passed. Declared drift includes both source locations, excludes a policy-authorized override and preserves uncertainty for masked input. Coverage distinguishes absent observations from observed zero and retains skip evidence.

CW004 cycle diagnostics preserve a proven inner cycle when unresolved guards can extend it into a larger possible cycle. The proof contains only observed or derived edges with established guards. The final gate passed 70 Windows and 71 native Ubuntu-D Rust tests, 58 Compose and rule-oracle tests, and the ten-view Edge smoke.

E02 now has a frozen 16-case CW004 holdout across published ports, environment file selection, and profile selection. The pinned Compose run agreed with 15 frozen labels. Among 12 supported agreed cases, the scanner had seven true positives, no false positives, and two inconclusive clean cases. The evaluator exited 2 because the remaining nested profile case disagreed with the frozen label. Both receipts preserve the disagreement and the second corrects span scoring against the actual file bytes. The product rules and fixture labels did not change between runs.

E08 full-scan density measurement passed all 30 exact-result checks across 100, 1k and 10k keys. The Windows release build met the configured time and memory goals. At 10k keys, one and six references per binding had median times of 89.9 ms and 156.0 ms. Both the failed generator run and verified receipt are retained.

All 60 paired incremental and full core results matched. Incremental resolution evaluated fewer keys but was slower by median in the twelve tested workloads. In the densest 10k-key local-edit case, full and incremental medians were 141.8 ms and 166.5 ms.

The incremental resolver now reuses the previous dependency index and avoids grouping records when key order matches. Sixty paired results still matched. At 10k keys and six references per derived key, the local-edit median dropped from 172.0 ms in the repeated baseline to 134.3 ms. Shared edits remained slower incrementally than full resolution. The Windows gate passed 70 Rust tests and Ubuntu-D passed 71 with a dedicated offline crate cache.

The independent predicate solver oracle matched all 48 new queries, including missing vs. null vs. empty, string membership, infeasible assumptions and equal-cost witnesses. It verifies assignments, individual deltas and ranked costs for one and three results in both requested search strategies.

E07 controlled fixtures verified four ablations. Scope removal caused one false positive and one miss among six scenarios. Suppressing report sources preserved statuses and removed exact attribution. Satisfied-subtree pruning reduced one guarded UNSAT fixture from 16,385 to 29 visited nodes. The full verifier rejected every deliberately incomplete projected witness, while the corresponding experiment without verification emitted them as SAT.

Studio passed all ten views at 390 px and 320 px without page-width overflow. The fix constrains file inputs and preserves the workspace selector's accessible name in English and Traditional Chinese. The browser smoke also activates navigation by keyboard and checks that focus enters the main view. Both Studio API tests passed after the pinned Ubuntu-D Docker engine became available.

Fresh native Windows and Linux development archives were built in `dist/rechecked-20261128/` with SHA-256 checksums. Five automated archive quickstarts passed on each platform. Median time from extraction through a source-backed diagnostic was 283 ms on Windows and 94 ms on Linux. Linux was tested in a loopback-only namespace. Windows used a minimal environment with no enforced network isolation.

The VS Code 1.148.0 Extension Development Host passed with the current Windows CLI and a fresh profile. It showed CW002, surfaced the host interpolation value in `compose.yaml`, jumped to the declaration in `.env.example`, and refreshed the hover after saving an edit to the temporary fixture. The initial hover test failed because VS Code assigns Compose files a dedicated language ID. The providers now support that ID alongside YAML.

The frozen CW004 profile case reproduced its discrepancy at `e98d6fa` with the pinned Compose build. The upstream compose-go source confirms that v2.9.1 expands an operator's operand before looking up the outer variable. The project retains the frozen labels and records the conformance gap in `docs/semantics/SUPPORT.md`.

The local release dry-run packaging step passed with the native Windows and Ubuntu-D binaries. It verifies the newly generated archive, confirms its digest after the smoke test, and includes `SHA256SUMS` in the hosted workflow's artifact paths. A GitHub-hosted run still requires a configured repository.

The Windows VS Code 1.148.0 Development Host ran all four analysis commands with the native CLI from the verified archive. It showed the committed `HOST_PORT` change from 8081 to 8080 despite the working copy containing 8180. The file picker cancelled cleanly, a submitted domain produced a verified 8180 witness, and the repair preview displayed `+HOST_PORT=9080` with the source bytes unchanged. The test drove VS Code's own input and file dialogs in a disposable profile. `python scripts/test_vscode.py --code <Code.exe> --binary <configwitness.exe>` exited 0.

CW-P10-09 ran `benchmarks/scripts/semantic_diff.py` with the verified native development archives on Windows and Ubuntu-D. Both commands exited 0. All 60 observations matched hand-labeled effective changes, both revision IDs, file paths and available downstream paths. The changed-file baseline matched four of six labels. Changing an unselected fallback produced no downstream path. Both receipts are listed in `benchmarks/README.md`.

CW-P10-10 reran `benchmarks/scripts/solver_predicate_oracle.py` on Windows with `--comparison-out`. Exit 0. All 48 queries matched an independent enumerator. Cost-aware search lowered cost and changed fewer keys in five of the eight satisfiable cases compared with the first independently validated violating assignment in the declared domain order. Runtime replay is outside this comparison.

CW-P10-11 ran `benchmarks/scripts/repair_baseline.py` with the native Windows CLI and pinned Ubuntu-D Compose. Final exit 0. Two Git-applied preview patches satisfied both declared conditions and one prohibited edit was refused. The first-literal baseline broke a protected condition twice and left the original target unresolved once. Two failed setup receipts record the incomplete scenario and mismatched repair-domain owner. The experiment did not start containers.

CW-P10-12 ran `benchmarks/scripts/control_input_robustness.py` against the native archives. Both Windows and Ubuntu-D exited 0 with 39 matching outcomes each. Invalid version, unknown field, wrong type, malformed UTF-8, an oversized valid document and 32 seeded truncations exited 2 with empty stdout. Valid scanning redacted the synthetic secret. Strict scanning retained a Compose issue and exited 3. The receipts record zero timeouts.

The current `dist/rechecked-20261128/configwitness-0.1.0-dev.vsix` was built with VSCE 4.1.1, installed into a fresh Windows VS Code 1.148.0 profile, and listed as `configwitness-dev.configwitness@0.1.0`. The installed extension code matched the source bytes. All editor workflows passed again using the installed package and the Windows CLI archive. All three hashes in the local `SHA256SUMS` matched their artifacts.

The `scenario --draft <file> [--base <file>]` CLI command converts a Studio download to a complete scenario document. The loopback test downloaded a draft, materialized it on the CLI, and compared the resulting scan JSON with Studio field for field. The test uses a non-default base with its own scan limits. Both entry points share validation for the draft version, profile names, scenario ID, relative paths and selector limits.

Studio can import an independent base draft and compare it with the current draft under the configured drift policy. Edge and the loopback API verified both source spans on a newly reported difference. Switching back to the launch scenario removed that difference because the policy allowed the original pair.

The CPython 3.12.10 suite added 17 integer-cast cases for separators, whitespace, signed bounds and invalid or unmodelled inputs. Five valid inputs initially returned Unknown. The updated scanner resolves all five at their original source line and preserves uncertainty beyond signed 64-bit values and ASCII digits. The Windows phase gate and all 75 selected Python and Studio API tests exited 0.

Studio Config Explorer now groups the scanned source inventory by directory. Selecting a file filters the setting list and opens an evidence preview with source coordinates, scoped values, and coverage issues. Edge verified root and nested selection, redaction, omitted files, restored keyboard focus, and open-preview reflow at 320 px. The test harness retries temporary Windows locks on Edge's startup port file.

The new frozen CW005–CW007 holdout ran 17 cases against pinned Ubuntu Compose. The reference matched all frozen labels. The scanner found all eight defects and no false positives in 16 supported cases, with exact source lines. The gate exited 1 because the out-of-scope namespace case expected Unknown and the default host model produced a proven finding. The frozen case and raw receipt are retained.

Refreshed Windows and Ubuntu-D archives are available in `dist/studio-source-refresh-20261128/` with the previously verified VSIX. Five fresh extractions per platform reached a source-backed diagnostic, with medians of 289 ms on Windows and 95 ms on Linux. Linux ran in a loopback-only namespace. The extracted Windows CLI passed the full Edge smoke. The newly built native Ubuntu-D release passed paired draft and CLI interchange checks, and the three archive hashes matched `SHA256SUMS`.

For case-sensitive POSIX scenarios, Pydantic string settings now apply explicit process metadata in declared alias order and respect `env_ignore_empty`. The selected value points to its metadata span and the source default stays in the report. Omitted and redacted aliases retain uncertainty. Nine targeted checks passed against pinned Pydantic Settings, including four previously failing effective-value cases. The Windows phase gate and all 84 selected Python and Studio API tests exited 0.

The Pydantic adapter also matches case-insensitive ASCII aliases while preserving the original declaration spelling and metadata span. A folded alias with multiple declared spellings stays Unknown. The Windows gate, 93 selected Python and Studio API tests, and the full Edge smoke exited 0.

Explicit Pydantic environment overrides now coerce supported decimal integers and Boolean strings. A bounded integer override can trigger CW002 at the declaring field and its metadata source, including a required field with no default. Eleven pinned differential cases reproduced the previous gap and passed after correction. Inputs outside the modeled conversion subset keep a coverage issue and Unknown value. The Windows gate, 104 selected Python and Studio API tests, and the full Edge smoke exited 0.

The final local build for this milestone is in `dist/local-acceptance-20261128/`. The Windows and native Ubuntu-D archives each passed five fresh extractions and the paired draft checks. Windows also passed 48 packaged rule and Studio API checks, all ten Edge views, 39 CLI robustness cases, and the VS Code command smoke. Linux ran the archive quickstart in a loopback-only namespace and verified a native typed-bound diagnostic with both source spans. The archived CLI builds and verified VSIX match `SHA256SUMS`.

A Tailscale exit node restored GitHub access from Windows. GitHub confirmed that `main` points to the pushed commit. The owner explicitly authorized public pushes to `Ian684/ConfigWitness` and the macOS dry run. License and release publication remain separate gates.

The first [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46130340942) failed before testing on Ubuntu 26.04 because Setup Python could not install Python 3.12.10. Matrix fail-fast canceled macOS and Windows. Commit `ded1e93` pins Ubuntu 24.04 and allows each platform to finish independently in both workflow files. The official Python manifest check and `git diff --check` exited 0.

[Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46130644375) and [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46130629034) both concluded success on `ded1e93` on Windows x64, Ubuntu 24.04 x64, and macOS ARM64. The dry run uploaded all three development archives with checksum manifests. The [macOS artifact](https://github.com/Ian684/ConfigWitness/actions/runs/46130644375/artifacts/15256784637) ran doctor, demo, scan and witness from a fresh extraction. The macOS tarball SHA-256 is `59b42745a40db5e805ddb423d4c23083e7be58d269d440090e631c82af85660d`.

Commit `c51aa74` preserves undisclosed Compose service environment inputs as Unknown. The independent Compose tests first reproduced false certainty for direct substitution and fallback. After the fix, `python scripts/check.py`, the offline release build and 149 selected Python tests exited 0 on Windows, using the pinned Ubuntu-D Compose package for its oracle. The unchanged 17-case multi-rule holdout exited 0. Eight defects were detected at the expected source lines, eight controls stayed clear, and the single unsupported case stayed Unknown. The [raw receipt](benchmarks/raw/multi-rule-holdout-windows-20261128-host-uncertainty.json) records the fixture and binary hashes.

Commit `50b1ca8` validates required variables in Compose default, alternative and error-message operands, including operands that do not supply the selected value. The independent oracle reproduced the gap in three variants before the fix. Afterward, `python scripts/check.py`, the offline release build, 152 selected Python tests and the 17-case multi-rule rerun exited 0. The [CW004 rerun](benchmarks/raw/compose-cw004-holdout-windows-20261128-nested-validation.json) exited 2. The scanner now reported the profile defect with its source span, agreeing with the pinned Compose build. The original frozen label still disagrees with the reference. Broader E01–E10 coverage and an independently labeled replacement evaluation remain open.

On `fe5cb91`, [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46131924655) and [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46131957269) concluded success on Windows x64, Ubuntu 24.04 x64 and macOS ARM64. All three development artifacts were uploaded. The [macOS archive](https://github.com/Ian684/ConfigWitness/actions/runs/46131957269/artifacts/15257534781) passed a fresh extraction and its tarball SHA-256 is `705e3fb12ec733fb2e8b6e1b7ddf0e6fa53214be2a1161e803fad8343d6bd698`. The local release build also passed 30 Git diff observations, 39 robustness cases, the Edge smoke across ten views, and the synthetic Docker run that reproduces the original failure and accepts the repair.

The CW004 follow-up was committed before measurement at `9ffe5eb`. Its [receipt](benchmarks/raw/compose-cw004-followup-windows-20261128.json) records 14 matching reference labels, six supported defects with exact source coverage, and exit 2. One control expected a clear profile from `PROFILE_TOKEN`, which the scanner redacts by policy. A separate public-name versus secret-name test reproduced the behavior without exposing the synthetic value. Both frozen evaluations retain their original labels.

Commit `77e288d` removed the blanket coverage issue for resolved standard and raw Compose env files and reports expansion-limit failures explicitly. The targeted controls failed before correction. Afterward, `python scripts/check.py`, 155 selected Python tests, the offline release build and the 17-case multi-rule evaluation exited 0. The original CW004 evaluator still exits 2 for the frozen profile label. Both valid env-file controls in that evaluation now report clear.

Commit `6355214` preserves uncertainty for short- and long-form Compose ports when a host variable is undisclosed. The scanner retains independent port declarations and validates required siblings in a long-form port. Declared absence still activates the fallback. The Windows Rust and schema gate, 158 selected Python tests, the offline release build, the 17-case multi-rule evaluation and 39 robustness cases exited 0.

Commit `8076443` extends the partial host-input model to profile activation and env-file selection. The scanner omits an uncertain profile's service from resolved values and retains independent services. An unresolved env-file selection leaves file-derived values unproven and preserves explicit service environment values. The two reference tests failed before the correction, then passed with the full Windows Rust and schema gate, 160 selected Python tests, the offline release build and the 17-case multi-rule evaluation. Frozen labels were unchanged.

On `eb4aa52`, [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46133858863) and [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46133879828) succeeded on Windows x64, Ubuntu 24.04 x64 and macOS ARM64. The hosted Linux ZIP digest and contained tarball checksum matched. Five fresh archive extractions produced a source-backed diagnostic with medians of 279 ms on [Windows](benchmarks/raw/archive-quickstart-windows-20261128-structural.json) and 95 ms in a loopback-only [Ubuntu-D namespace](benchmarks/raw/archive-quickstart-linux-20261128-structural.json). The latest native Windows binary also passed Studio's ten-view Edge smoke, the isolated Docker repair replay and [all 30 density checks](benchmarks/raw/dependency-density-windows-20261128-structural.json).

At `15c61ae`, the Dockerfile scanner began resolving global ARG defaults when a stage consumes them. The oracle reproduced the old gap and then matched all 12 declared environment values in an isolated scratch image, including the prior instruction's value, cross-stage ENV inheritance and the final ENV byte span. The Windows Rust and schema gate, offline release build and 161 selected Python tests exited 0.

The same fixture passed in two builder modes. Docker Engine 29.1.3's classic builder requires the consumed ARG value to pass through ENV for the child stage. BuildKit v0.26.2 with Ubuntu Buildx `0.30.1-0ubuntu1~24.04.1` inherited it directly and matched all 13 declared scanner values. The Buildx package was verified against the Ubuntu index's SHA-512 and extracted into a project-local test directory.

The Dockerfile revision `34732b4` passed [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46134951377) and [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46134972863) on Windows x64, Ubuntu 24.04 x64 and macOS ARM64.

The E04 [Z3 comparison](benchmarks/raw/solver-smt-windows-20261128.json) agreed on all 96 full and sliced strategy results over 48 inputs and independently verified 24 optimal costs. The evaluator exited 1 at 95/96 when one reported cost was changed in a temporary receipt. The separate 48-case predicate oracle and three-case repair baseline both exited 0 on the same release binary. The wider E01–E10 and release acceptance gates remain open.

The [typed-predicate Z3 comparison](benchmarks/raw/solver-predicate-smt-windows-20261128.json) agreed on 48 strategy and witness-limit comparisons across 12 inputs. It proved 18 ranked costs and checked the validity and costs of the CLI assignments, including missing, null, empty strings, string membership and ties. A temporarily altered witness with its original cost produced exit 1 at 47/48. The [enumeration input](benchmarks/raw/solver-predicate-oracle-windows-20261128-smt-input.json) records the source commit and binary hash.

Native Windows CPython and Pydantic Settings 2.10.1 confirmed that case-sensitive aliases look up the uppercase process environment snapshot. Five differential cases cover uppercase, lowercase and mixed-case aliases, missing inputs and ignored empty values. Four cases reproduced incorrect defaults before correction. The scanner preserves the winning metadata spelling and leaves case collisions inconclusive. `python scripts/check.py`, 166 selected Python tests and the offline release build exited 0.

At `5b25680`, all 56 static Compose oracle tests passed using the official Windows x64 Compose 2.40.3 binary after SHA-256 verification. The same suite passed with the pinned Ubuntu-D reference in the full regression run. The [Windows receipt](benchmarks/raw/compose-native-windows-20261128.json) includes individual outcomes and the hashes of both binaries. The original 17-case multi-rule evaluation still exits 0.

GitHub [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46142512435) and the [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46142533995) both succeeded on `5b25680` across Windows x64, Ubuntu 24.04 x64 and macOS ARM64.

The E09 fixed parser corpus checks that source spans retain the selected path and can slice the original UTF-8 after edits at character boundaries. Seven parser/format entries each validate a CRLF seed with multibyte text before applying deterministic replacements. The Windows robustness test and full workspace, Clippy and schema gate exited 0.

The native Windows junction control proves the fixture is reachable through ordinary filesystem reads. Workspace discovery omits it, and selecting it as the scan subroot returns `RootUnavailable`. The full Windows gate exited 0. This host requires extra privilege to create file symlinks. The existing Unix test covers file and directory symlinks.

On `5d01cf6`, [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46143214734) passed on all three platforms. The macOS ARM64 job checked the upstream Compose 2.40.3 binary SHA-256 before running the native static differential suite. All 56 cases passed. See the [per-case receipt](benchmarks/raw/compose-native-macos-20261128.json).

The [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46143090765) at `9c75c96` produced five verified archive quickstarts per runner. Median time through the first source-backed diagnostic was 158 ms on [Windows x64](benchmarks/raw/archive-quickstart-hosted-windows-20261128.json), 75 ms on [Ubuntu x64](benchmarks/raw/archive-quickstart-hosted-linux-20261128.json), and 56 ms on [macOS ARM64](benchmarks/raw/archive-quickstart-hosted-macos-20261128.json). Each receipt matched the corresponding archive checksum and contained five fresh extractions. These hosted runs used ordinary runner networking. The earlier isolated Linux run provides separate offline evidence.

The E08 harness at `d451319` evaluated the Windows and Linux release binaries from the hosted `9c75c96` archives on local Windows and Ubuntu-D. All 60 full scans matched the independent expected values and graph and shared the same six fixture hashes across platforms. At 10k keys with six references per binding, Windows measured 151 ms median, 160 ms nearest-rank p95 and 41.4 MiB sampled peak working set. Ubuntu-D measured 155 ms median, 165 ms nearest-rank p95 and 51.5 MiB sampled peak RSS. Both size gates passed. The 100-key Ubuntu-D runs finished before a usable peak sample. [Windows receipt](benchmarks/raw/dependency-density-windows-20261128-hosted-binary.json) · [Ubuntu-D receipt](benchmarks/raw/dependency-density-linux-20261128.json)

The Windows junction commit `c306943` passed [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46143638213) on Windows, Ubuntu and macOS.

The Python adapter resolves all 67 non-ASCII decimal blocks in the pinned CPython 3.12.10 Unicode database. The model preserves the original read span and enforces the reference default 4,300-digit limit and the IR's signed 64-bit range. Three focused comparisons reproduced the old behavior before the correction. The Windows Rust and schema gate, offline release build, and 240 selected Python, Compose, Docker and Studio tests passed.

Pinned Pydantic accepts integer strings with an all-zero fractional suffix. Six control cases reproduced Unknown results before the scanner modeled these strings. The model strips the suffix before bounded integer parsing, retains metadata evidence, and preserves inclusive-bound findings at both ends. All 23 typed Pydantic cases and 252 selected Python tests passed with the Windows Rust and schema gate and offline release build.

At `6b47ce4`, [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46144157771) and [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46144158965) both passed on Windows, Ubuntu and macOS.

The [E09 Windows mutation run](benchmarks/raw/parser-mutation-windows-20261128.json) at `23d149e` completed 700,000 generated inputs across seven parser/format entries in 15.8 seconds. The test checked source span boundaries for produced results. 186,824 inputs produced primary spans. The command exited 0 within its 180-second deadline, and the ordinary workspace gate also passed.

The Pydantic commit `f63d77e` passed [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46144422742) and [Release dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46144423406) on Windows, Ubuntu and macOS.

Studio Benchmark & Replay now offers 17 embedded receipts across E01–E10. The session API and browser export preserve the original JSON bytes. The incomplete frozen CW004 outcome remains visible. The three Studio API tests and all ten Edge views passed, including loading the incomplete result, switching to E09, downloading its receipt and matching it to the original file. Mobile reflow, keyboard checks, and the Rust and schema gate also passed.

Reports & Settings now displays the launch scenario's limits and the standard Studio job budget. The in-memory cache can be cleared after confirmation. Active or cancelling jobs prevent clearing. The API and Edge checks covered denial, cancellation, removal of old results and a subsequent scan with a new identifier. The browser also checked that focus starts on Cancel. Windows Rust, schema, loopback and browser gates passed.

Studio receipt downloads and cache clearing are documented in the [OpenAPI contract](docs/api/openapi.json). The document passed validation against the OpenAPI 3.1 schema dated 2022-10-07. Hosted [Checks](https://github.com/Ian684/ConfigWitness/actions/runs/46145593328) passed on all three platforms for `3c9b914`.
