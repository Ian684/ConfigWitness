
# Development acceptance

This ledger records local and hosted verification of the ConfigWitness 0.1.0 development build. V1.0 acceptance remains open.

The [V1.0 preparation receipt](../benchmarks/raw/v1-acceptance-prep-bc0315e-20261129.json) and [Traditional Chinese operator handoff](release-handoff-zh-TW.md) link the automated reruns and the prepared human test fixture. The [CW004 adjudication](cw004-historical-adjudication.md) records all three differences keeping the two historical suites at exit 2.

| Deliverable | Status | Evidence |
|---|---|---|
| Scoped static configuration analysis | VERIFIED | Working-tree scanner, committed snapshot comparison, scoped key resolution, and declared container-to-Python sources. Pinned reference checks cover the documented static subset. |
| Rule and evidence reports | VERIFIED | Typed rules, explicit scenario comparisons and coverage evidence. Actual CLI-generated SARIF passed the official OASIS validator. |
| Finite-domain witness | VERIFIED | Independent enumeration matched 96 queries, including 48 SAT, 16 UNSAT and 32 unknown outcomes. |
| Sample repair and replay | VERIFIED | The packaged Windows CLI found a new guarded CW006 in a real synthetic Git comparison. The workspace solver found an optimal cost-2 witness. The patch passed Git's check, and an isolated Docker fixture reproduced the original failure and accepted the verified repair. |
| CLI packaging | VERIFIED | The [`286005b` hosted dry run](https://github.com/Ian684/ConfigWitness/actions/runs/46271212742) passed five fresh extractions per runner on Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. Each verified a source-backed quickstart, the shipped SDK and 19 document links. The exact Linux archive passed a loopback-only quickstart, Studio and repair replay. [Package digest and license receipt](../benchmarks/raw/package-license-verification-286005b-20261129.json) |
| Studio | PARTIAL | [Four hosted browsers](https://github.com/Ian684/ConfigWitness/actions/runs/46166276369) exercised the ten React views and shared inspector. Tests cover narrow-screen reflow at 390 px and 320 px, localized names, keyboard navigation, opt-in apply, replay and cancellation. The [Linux archive check](../benchmarks/raw/offline-studio-linux-cf179ab-20261129.json) verified the exact Vite bundle and authenticated demo in a loopback-only namespace. Manual assistive-technology review remains open. |
| VS Code and MCP | PARTIAL | The [four hosted editors](https://github.com/Ian684/ConfigWitness/actions/runs/46164349528) passed the extension smoke. A fresh Windows profile installed the [verified VSIX](../benchmarks/raw/vsix-picker-acceptance-windows-20261129.json). [Windows](../benchmarks/raw/vscode-native-picker-windows-20261128.json), [Ubuntu GTK](https://github.com/Ian684/ConfigWitness/actions/runs/46170815383/job/141058611473), [Apple Silicon](https://github.com/Ian684/ConfigWitness/actions/runs/46272397501/job/141376000356) and [Intel](https://github.com/Ian684/ConfigWitness/actions/runs/46272844539/job/141377403707) verified cancellation, both file selections and saved JSON. MCP stdio handshake, allowlist and selected tools passed. A later Apple Silicon attempt timed out after selecting the domain. |
| GitHub Actions and SDK | VERIFIED | The [SARIF example](https://github.com/Ian684/ConfigWitness/actions/runs/46147781971) generated a redacted and schema-validated Actions artifact with repository-relative locations. The run skipped the opt-in Code Scanning job. The Python SDK explained the service port from the bundled Linux archive in the same isolated network namespace. |
| CW004 release criterion | VERIFIED | Ian684 approved the [prospective acceptance set](cw004-historical-adjudication.md) on 2026-11-29. Both pinned references exited 0 with exact evidence for three defects, four clear controls and four registered Unknowns. Both historical suites retain exit 2. |
| Full experimental evaluation | PARTIAL | The [latest reference matrix](../benchmarks/raw/cw009-provenance-verification-286005b-20261129.json) passed 289 tests and repeated the accepted CW004 gate. Fresh CW009 cases revealed two missing source relationships, and both pinned references passed the post-fix regression. The blind receipts retain the original failures. Broader independent coverage and the full experiment ledger remain open. |
| License and release publication | PARTIAL | Ian684 approved the [MIT license](../LICENSE). All four CLI archives include all 83 checked notice files for the locked Rust dependencies and the Studio bundle notice. The [installed VSIX and package receipt](../benchmarks/raw/package-license-verification-4220d94-20261129.json) record the same project license. Formal publication still needs owner approval after release acceptance. |

## Product and engineering evidence

The tested workflow connects source evidence, effective Git changes, verified counterexamples and repair. [One guarded regression](../benchmarks/raw/repair-all-interface-parity-cf179ab-windows-wsl-20261129.json) used the extracted Windows CLI at `cf179ab` with the installed VSIX. It produced matching evidence in Studio, MCP and VS Code and replayed the failure and repair in Docker. A selected scenario declares container-to-process links so identically named settings can remain independent. A single Rust core powers CLI, browser API, MCP and editor integration. The work in this session used one development agent and no external AI API.

The README presents a 24.5-second capture from a single synthetic Git, CLI and Docker run. The [terminal recording](demo.cast) and [same-run receipt](../benchmarks/raw/repair-demo-recording-windows-wsl-20261128.json) are included. Local packages, checksums, an English quickstart and a Traditional Chinese guide are available. Public adoption is unmeasured.

| V1 objective | Verified evidence | Open evidence |
|---|---|---|
| Innovation | In the controlled scope ablation, merging host and service scopes produced one miss and one false positive. The full evidence chain supports a scoped diff, a verified witness, a patch and independent replay. | Wider independent defect coverage. |
| Technical depth | Typed rules and source coordinates, reproducible semantic Git diffs, bounded solver checking and native package verification. The independent integer and predicate solver suites matched 96 and 48 queries respectively. | Complete independent defect coverage and additional adapter semantics. |
| Single-agent development | One shared core powers all four interfaces. The task ledger records commands and outcomes, and raw receipts retain failed as well as successful runs. | Finish the open gates using the same test entry points. |
| Open-source usability | Windows, Ubuntu and macOS development archives reach a source-backed fixture diagnosis. The installed VSIX executes the verified editor workflows. | License and release publication approval and observed human usability. Public adoption is unmeasured. |

To rerun the browser smoke, build the debug CLI with `cargo build --locked -p configwitness` and set `CW_TEST_BROWSER` to the full Chromium, Chrome or Edge executable path. Run `node scripts/test_studio_browser.mjs` using Node.js 22 or later. The script creates a temporary Git repository and browser profile. Use `CW_TEST_BIN` to select an existing CLI binary.

To rerun the VS Code smoke, run `python scripts/test_vscode.py --code <editor executable> --binary <ConfigWitness CLI>`. Put Git on PATH. The runner opens a separate editor window with a temporary profile and fixture repository, then drives the editor's inputs and file picker through a loopback debugging connection.

The VS Code smoke workflow runs the same built-in picker test with pinned VS Code 1.148.0 archives on Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. The workflow checks each Microsoft download's SHA-256 before launching the editor. The `native_linux_dialogs` input also exercises real GTK open and save windows under X11. [Microsoft release downloads](https://code.visualstudio.com/updates/v1_148)

To verify a development VSIX, run `vsce package --no-dependencies --allow-missing-repository --out <archive>` from `extensions/vscode`. Install the archive with `code --user-data-dir <sandbox profile> --extensions-dir <sandbox extensions> --install-extension <archive>`. Pass its installed folder as `--extension` to the smoke runner. VSCE 4.1.1 built the local archive with the approved MIT text.

To package a CLI binary, first run `cargo fetch --locked`, `python scripts/inventory_dependency_licenses.py --out <inventory>` and `python scripts/prepare_dependency_notices.py --inventory <inventory> --out-dir <notices>`. Pass `--third-party-notices <notices>` to `scripts/package_dev.py` with the binary, platform and output directory. In the archive, the index under `third-party-notices/` maps Rust dependencies to full notice texts. The Studio notice is in `apps/studio/generated/`.

- [Experiment ledger](../benchmarks/README.md)
- [Related tools and research](research/RELATED_WORK.md)
- [Known issues](../KNOWN_ISSUES.md)
- [Resumption status](../STATUS.md)
