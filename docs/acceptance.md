
# Development acceptance

This ledger records local and hosted verification of the ConfigWitness 0.1.0 development build. V1.0 acceptance remains open.

| Deliverable | Status | Evidence |
|---|---|---|
| Scoped static configuration analysis | VERIFIED | Working-tree scanner, committed snapshot comparison, scoped key resolution, and declared container-to-Python sources. Pinned reference checks cover the documented static subset. |
| Rule and evidence reports | VERIFIED | Typed rules, explicit scenario comparisons and coverage evidence. Actual CLI-generated SARIF passed the official OASIS validator. |
| Finite-domain witness | VERIFIED | Independent enumeration matched 96 queries, including 48 SAT, 16 UNSAT and 32 unknown outcomes. |
| Sample repair and replay | VERIFIED | The packaged Windows CLI found a new guarded CW006 in a real synthetic Git comparison. The workspace solver found an optimal cost-2 witness. The patch passed Git's check, and an isolated Docker fixture reproduced the original failure and accepted the verified repair. |
| CLI packaging | VERIFIED | The [hosted dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46159961797) passed five fresh extractions per runner on Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. Each verified a source-backed quickstart, the shipped SDK and 17 document links. The [archive matrix](../benchmarks/raw/studio-archive-matrix-72f036d-20261128.json) records the four package, binary and Studio bundle digests. |
| Studio | PARTIAL | Edge exercises ten workflows, reflow at 390 px and 320 px, localized workspace labels and keyboard navigation. API fixtures verify opt-in apply, isolated replay and cancellation. The [Linux archive check](../benchmarks/raw/offline-studio-linux-72f036d-20261128.json) verified the exact Vite bundle and authenticated demo in a loopback-only namespace. Manual assistive-technology review and migration of the remaining views are open. |
| VS Code and MCP | PARTIAL | A fresh Windows VS Code 1.148.0 profile installed the [verified VSIX](../benchmarks/raw/vsix-rules-acceptance-windows-20261128.json). The Development Host passed Problems, Compose hover, Go to Definition, save refresh, Git diff, witness and read-only repair preview. A separate [Windows native-dialog check](../benchmarks/raw/vscode-native-picker-windows-20261128.json) verified cancellation, both file selections and exact JSON parity with the CLI. MCP stdio handshake, allowlist and selected tools passed. Native macOS and Linux dialogs remain open. |
| GitHub Actions and SDK | VERIFIED | The [SARIF example](https://github.com/Ian684/ConfigWitness/actions/runs/46147781971) generated a redacted and schema-validated Actions artifact with repository-relative locations. The run skipped the opt-in Code Scanning job. The Python SDK explained the service port from the bundled Linux archive in the same isolated network namespace. |
| Full experimental evaluation | PARTIAL | Focused CW001 comparison, the passing 17-case multi-rule holdout, 12-case CW008 and CW010 holdouts, finite-domain oracles, 1k and 10k scan timings, and synthetic repair replay. The original CW004 holdout has a reference disagreement with one frozen label. See the experiment ledger. |
| License and release publication | BLOCKED | The local notice draft contains the verified upstream notices for 126 Rust dependencies and the bundled Studio license text. The project license and release publication still need owner approval. |

## Product and engineering evidence

The tested workflow connects source evidence, effective Git changes, verified counterexamples and repair. [One guarded regression](../benchmarks/raw/repair-all-interface-parity-packaged-windows-wsl-20261128.json) used the extracted CLI and produced matching evidence in Studio, MCP and an actual VS Code Development Host. A selected scenario declares container-to-process links so identically named settings can remain independent. A single Rust core powers CLI, browser API, MCP and editor integration. The work in this session used one development agent and no external AI API.

The README presents a 24.5-second capture from a single synthetic Git, CLI and Docker run. The [terminal recording](demo.cast) and [same-run receipt](../benchmarks/raw/repair-demo-recording-windows-wsl-20261128.json) are included. Local packages, checksums, an English quickstart and a Traditional Chinese guide are available. Public adoption is unmeasured.

| V1 objective | Verified evidence | Open evidence |
|---|---|---|
| Innovation | In the controlled scope ablation, merging host and service scopes produced one miss and one false positive. The full evidence chain supports a scoped diff, a verified witness, a patch and independent replay. | Fresh independently labeled CW004 evaluation and wider defect coverage. |
| Technical depth | Typed rules and source coordinates, reproducible semantic Git diffs, bounded solver checking and native package verification. The independent integer and predicate solver suites matched 96 and 48 queries respectively. | Complete independent defect coverage and additional adapter semantics. |
| Single-agent development | One shared core powers all four interfaces. The task ledger records commands and outcomes, and raw receipts retain failed as well as successful runs. | Finish the open gates using the same test entry points. |
| Open-source usability | Windows, Ubuntu and macOS development archives reach a source-backed fixture diagnosis. The installed VSIX executes the verified editor workflows. | License and release publication approval and observed human usability. Public adoption is unmeasured. |

To rerun the browser smoke, build the debug CLI with `cargo build --locked -p configwitness` and set `CW_TEST_BROWSER` to the full Chromium, Chrome or Edge executable path. Run `node scripts/test_studio_browser.mjs` using Node.js 22 or later. The script creates a temporary Git repository and browser profile. Use `CW_TEST_BIN` to select an existing CLI binary.

To rerun the VS Code smoke, run `python scripts/test_vscode.py --code <editor executable> --binary <ConfigWitness CLI>`. Put Git on PATH. The runner opens a separate editor window with a temporary profile and fixture repository, then drives the editor's inputs and file picker through a loopback debugging connection.

The VS Code smoke workflow runs the same test with pinned VS Code 1.148.0 archives on Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. The workflow checks each Microsoft download's SHA-256 before launching the editor. It uses the editor's built-in picker. [Microsoft release downloads](https://code.visualstudio.com/updates/v1_148)

To verify a development VSIX, run `vsce package --no-dependencies --allow-missing-repository --skip-license --out <archive>` from `extensions/vscode`. Install the archive with `code --user-data-dir <sandbox profile> --extensions-dir <sandbox extensions> --install-extension <archive>`. Pass its installed folder as `--extension` to the smoke runner. VSCE 4.1.1 built the local archive without publishing. The development packaging flag permits an archive before the license is approved.

- [Experiment ledger](../benchmarks/README.md)
- [Related tools and research](research/RELATED_WORK.md)
- [Known issues](../KNOWN_ISSUES.md)
- [Resumption status](../STATUS.md)
