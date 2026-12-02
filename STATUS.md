# Status

Confsequence 0.1.3 is a published preview and a finished portfolio project. The full AGENTS.md V1.0 gate is not claimed: the real-project evaluation is small (15 projects, one reviewer, not held out after its fixes), and there is no human usability study. The [acceptance ledger](docs/acceptance.md), [tasks](TASKS.md) and [verification history](docs/verification-history.md) link to the full evidence.

## Latest verified results

- **0.1.1 (2026-12-03).**
  - **crates.io:** `confsequence` and `confsequence-core` 0.1.1 are published. `cargo install confsequence` was verified on Windows.
  - **Online demo:** the read-only Studio is at https://ian684.github.io/Confsequence/ (Pages workflow). All ten views were checked live.
  - **Release:** the v0.1.1 release build failed its archive link check, because `docs/REAL_PROJECTS.md` was not packaged, so no v0.1.1 archives exist. The v0.1.2 build then stopped on a missing release-notes file. Both are fixed, and 0.1.3 is the first version with release archives.
- **[Real-project evaluation](docs/REAL_PROJECTS.md).** 15 public projects.
  - First run: no defect, 75 false positives, and 6 main Compose files not modelled.
  - After ADR-040: 0 false positives, and modelled dependencies rose from 132 to 498.
  - Reproduce with `benchmarks/real-projects/run.py`.
- [Confsequence v0.1.0](https://github.com/Ian684/Confsequence/releases/tag/v0.1.0) is published as a GitHub pre-release with four native archives, the VS Code extension and `SHA256SUMS`, built and verified by the tag-driven release workflow.

- The project is now Confsequence. The renamed `aa5e09e` passed the owner-dispatched [Release dry run](https://github.com/Ian684/Confsequence/actions/runs/46363819409) on four platforms and the [VS Code smoke](https://github.com/Ian684/Confsequence/actions/runs/46363927504), plus the local gate, reference suites and the 32-run release matrix.

- One [release matrix](benchmarks/raw/release-matrix-262290d-20261130/matrix.json) reran every frozen evaluation set, CW001 through CW010 plus E03, against the same release CLI and both pinned Compose references. All 32 runs matched their expected outcome. The two historical CW004 sets keep their documented exit 2.

- Prospective sets now exist for every rule family. New sets for CW003, CW005–CW007 and CW008 were frozen before running and checked against pinned Compose on Windows and Ubuntu-D. CW003 passed 8/8 and CW008 12/12 on their first runs. The CW005–CW007 set first scored recall 0.67 because its evaluator gave host bindings the wrong owner. After that fix it found 6/6 defects with exact evidence and cleared 7/7 legal cases. [Task rows CW-P10-40 to CW-P10-42](TASKS.md)

- `coverage --junit` reads CW010 observations from JUnit XML. It was checked against real pytest 8.4.2 reports and an independent XML reading. Expected failures and parameter identifiers keep gaps inconclusive. [Support notes](docs/semantics/SUPPORT.md)

- A [second prospective CW001 set](benchmarks/fixtures/PYTHON_GUARD_RELEASE_2.md) passed 12/12 on its first run with a release CLI built from `454086c`. It covers three new guard families. The frozen [boundary set](benchmarks/fixtures/PYTHON_GUARD_BOUNDARY_1.md) returned Unknown on all 12 unsupported-shape cases, with no silent clears. [Set 2 receipt](benchmarks/raw/python-guard-release-2-blind-c06cc20-windows-20261130.json) · [Boundary receipt](benchmarks/raw/python-guard-boundary-1-blind-8507c50-windows-20261130.json)

- The new E03 cases passed both pinned Compose references and 40 total packaged CLI observations after making the scenario inputs explicit. The first and intermediate evaluator receipts are preserved. The exact Windows archive also passed automated E10 Studio acceptance. [E03 and E10 evidence](benchmarks/README.md)

- The [prospective Windows CW002 set](benchmarks/raw/settings-platform-release-1-b6a4061-windows-20261129.json) passed all six frozen cases on the packaged `286005b` CLI against pinned Pydantic. Three defects and three legal controls matched across three source-selection families. The [historical rerun](benchmarks/raw/settings-source-regression-286005b-windows-20261129.json) also passed and retained two expected Unknown cases.

- The [latest four-editor matrix](https://github.com/Ian684/Confsequence/actions/runs/46273960639) passed at `622dbd9`. Both Mac architectures verified native cancellation, rules and domain selection, exact witness JSON and its saved path, and read-only repair. Windows and Ubuntu passed the standard editor smoke in the same run and had previously passed their native pickers.

- At `286005b`, Compose graph provenance tracks effective standard env-file consumers and profile selectors. Both pinned references agreed with all nine newly frozen CW009 labels. Their initial blind run recorded two false candidates. Both post-fix runs cleared all three supported consumers and kept all four expected candidates, with both unsupported rows visible. The [current verification receipt](benchmarks/raw/cw009-provenance-verification-286005b-20261129.json) also records 289 passing reference tests, the approved CW004 rerun and package-based Windows repair with the installed VSIX.

- The [prospective CW004 release set](benchmarks/fixtures/COMPOSE_CW004_RELEASE_CANDIDATE_1.md) was frozen at `39611a4` before testing. [Windows Compose](benchmarks/raw/cw004-release-candidate-39611a4-native-20261129.json) and [Ubuntu-D Compose](benchmarks/raw/cw004-release-candidate-39611a4-wsl-20261129.json) both exited 0 against the same packaged CLI. All three supported defects matched the host key and span, four legal cases were clear, and four explicitly uncertain or unsupported controls stayed Unknown. Ian684 accepted this set for CW004 release acceptance on 2026-11-29. The [historical adjudication](docs/cw004-historical-adjudication.md) retains both original exit-2 results.

- The [V1.0 preparation receipt](benchmarks/raw/v1-acceptance-prep-bc0315e-20261129.json) records 287 passing reference tests, 39 robustness checks, three repair controls and package-based repair replay on Windows and loopback-only Linux. The [operator handoff](docs/release-handoff-zh-TW.md) documents the staged synthetic fixture, expected witness and review steps.
- [Four native archive jobs](https://github.com/Ian684/Confsequence/actions/runs/46271212742) passed at `286005b`. Their [checked archive manifest](benchmarks/raw/package-license-verification-286005b-20261129.json) and installed-verified VSIX match `dist/v1-acceptance-prep-20261129/cw009-release-1/archives/SHA256SUMS`. The exact hosted Linux package also passed loopback-only quickstarts, Studio and Docker repair replay. The downloaded Windows package passed the same repair across CLI, Studio, MCP, the installed VSIX and Docker.

- Ian684 approved MIT for the project. The [four native archives](https://github.com/Ian684/Confsequence/actions/runs/46167652625) and the freshly installed VSIX contain the approved text. Each CLI archive contains 83 verified Rust notice files covering 126 dependencies and the Studio bundle notice, and passed five quickstarts, 19 document links and an authenticated Studio run. The Linux archive also passed with only loopback enabled. The [license receipt](benchmarks/raw/package-license-verification-4220d94-20261129.json) matches the artifacts staged in `dist/mit-ian684-20261129-hosted`.

- CW-P2-20 records host dependencies on effective bare Compose environment entries and resolved port declarations. Four graph tests failed before the change. The Windows offline release build, [286 pinned reference tests](benchmarks/raw/e01-oracle-matrix-cf179ab-windows-20261129.json) and the full Rust and schema gate passed afterward.

- [Four-platform packaging](https://github.com/Ian684/Confsequence/actions/runs/46166340940) at `cf179ab` verified Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. Each archive passed five fixture and SDK quickstarts, 17 local document links and the authenticated Studio demo with byte-identical bundled JavaScript. The four archives and the installed-verified VSIX at `855abdf` match `dist/verified-sdk-cf179ab/SHA256SUMS`. The exact Linux archive also passed the [offline CLI and SDK quickstart](benchmarks/raw/archive-quickstart-sdk-linux-isolated-cf179ab-20261129.json) and [offline Studio demo](benchmarks/raw/offline-studio-linux-cf179ab-20261129.json) with loopback as its only interface.
- [Native checks at `cf179ab`](https://github.com/Ian684/Confsequence/actions/runs/46166276369) passed on Windows, Ubuntu and both Mac architectures. The matrix exercises the ten React views, Dagre layout, shared evidence inspector, two mobile widths, keyboard controls and the pinned Compose comparisons.
- [Hosted VS Code tests](https://github.com/Ian684/Confsequence/actions/runs/46164349528) passed on Windows, Ubuntu and both Mac architectures. The [Windows native-picker check](benchmarks/raw/vscode-native-picker-windows-20261128.json) verified cancel, select and save. The [rebuilt VSIX](benchmarks/raw/vsix-picker-acceptance-windows-20261129.json) passed fresh installation. The latest Windows archive repeated the [guarded repair across CLI, Studio, MCP, VS Code and Docker](benchmarks/raw/repair-all-interface-parity-cf179ab-windows-wsl-20261129.json).
- The [latest diagnostic recheck](benchmarks/raw/detection-regression-286005b-20261129.json) used the exact GitHub Windows archive and reproduced the earlier inventory and metrics across all eight suites, including both historical CW004 exit-2 results. It also repeated the accepted CW004 set and both CW009 known-case checks. The [retrospective audit](benchmarks/raw/frozen-family-audit-9047a20-20261128.json) identifies 43 families across 106 frozen rows.
- The incremental resolver uses the cached topological order when the graph, key set and work budget permit. It matched a full rebuild in all 60 pairs on [Windows](benchmarks/raw/incremental-density-windows-20261129-cached-order.json) and [Ubuntu-D](benchmarks/raw/incremental-density-linux-20261129-cached-order.json). Some shared edits still trail full resolution.

## Open gates

Waiting on the owner: nothing. The project is a personal portfolio piece; the owner declined a human E10 session and a trademark search.

- The owner decided on 2026-11-30 not to run a human E10 session. An [agent-operated keyboard walkthrough](benchmarks/raw/usability-agent-walkthrough-20261130.json) is the E10 evidence; an [NVDA attempt](benchmarks/raw/screen-reader-attempt-nvda-20261130.json) was blocked because Windows kept the test window in the background.

- The 12-case CW001 guard split had eight passing scans and 50% proven recall in the [first packaged run](benchmarks/raw/python-guard-release-1-b64420f-blind-windows-20261129.json). The module default and bounded direct-call support now pass all 12 as [post-fix regressions](benchmarks/raw/python-guard-release-1-direct-call-regression-windows-20261129.json). A second frozen set of 12 cases then passed on its first run, and six unsupported shapes stayed Unknown. Coverage beyond these synthetic families remains open.

- The original CW009 and release-1 blind receipts preserve their false candidates. Both sets pass their post-fix regressions, and broader independently split coverage remains open. [CW009 experiment ledger](benchmarks/README.md)
- The newly frozen service env-file content family initially missed three required-input diagnostics. The corrected adapter retains the exact dotenv span and omits the error text. Both [Windows](benchmarks/raw/cw004-env-file-content-recheck-8fddc39-native-20261129.json) and [Ubuntu-D](benchmarks/raw/cw004-env-file-content-recheck-8fddc39-wsl-20261129.json) post-fix runs found all three defects and cleared all four legal cases. Independent evidence for additional families remains open.
- Automated E10 has verified evidence. The three-policy E05/E06 run replayed three optimal witnesses, two safe repairs and one correct refusal. The main remaining evaluation is broader independently split diagnostic coverage. [Experiment ledger](benchmarks/README.md)
- Formal publication requires separate owner approval under AGENTS.md §13 after release acceptance.

Run `python scripts/check.py` for the core gate. Install `scripts/schema-requirements.txt` and `scripts/oracle-requirements.txt` first, or point `PYTHONPATH` at project-local copies. Follow the commands in [TASKS.md](TASKS.md) to rerun the browser, editor and package checks. Keep the exact binary and reference versions with each new receipt.
