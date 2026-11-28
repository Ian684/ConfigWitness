# Status

ConfigWitness is a tested development build. V1.0 acceptance is open. The [acceptance ledger](docs/acceptance.md), [tasks](TASKS.md) and [verification history](docs/verification-history.md) link to the full evidence.

## Latest verified results

- Ian684 approved MIT for the project. The [four native archives](https://github.com/Ian684/ConfigWitness/actions/runs/46167652625) and the freshly installed VSIX contain the approved text. Each CLI archive contains 83 verified Rust notice files covering 126 dependencies and the Studio bundle notice, and passed five quickstarts, 19 document links and an authenticated Studio run. The Linux archive also passed with only loopback enabled. The [license receipt](benchmarks/raw/package-license-verification-4220d94-20261129.json) matches the artifacts staged in `dist/mit-ian684-20261129-hosted`.

- CW-P2-20 records host dependencies on effective bare Compose environment entries and resolved port declarations. Four graph tests failed before the change. The Windows offline release build, [286 pinned reference tests](benchmarks/raw/e01-oracle-matrix-cf179ab-windows-20261129.json) and the full Rust and schema gate passed afterward.

- [Four-platform packaging](https://github.com/Ian684/ConfigWitness/actions/runs/46166340940) at `cf179ab` verified Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. Each archive passed five fixture and SDK quickstarts, 17 local document links and the authenticated Studio demo with byte-identical bundled JavaScript. The four archives and the installed-verified VSIX at `855abdf` match `dist/verified-sdk-cf179ab/SHA256SUMS`. The exact Linux archive also passed the [offline CLI and SDK quickstart](benchmarks/raw/archive-quickstart-sdk-linux-isolated-cf179ab-20261129.json) and [offline Studio demo](benchmarks/raw/offline-studio-linux-cf179ab-20261129.json) with loopback as its only interface.
- [Native checks at `cf179ab`](https://github.com/Ian684/ConfigWitness/actions/runs/46166276369) passed on Windows, Ubuntu and both Mac architectures. The matrix exercises the ten React views, Dagre layout, shared evidence inspector, two mobile widths, keyboard controls and the pinned Compose comparisons.
- [Hosted VS Code tests](https://github.com/Ian684/ConfigWitness/actions/runs/46164349528) passed on Windows, Ubuntu and both Mac architectures. The [Windows native-picker check](benchmarks/raw/vscode-native-picker-windows-20261128.json) verified cancel, select and save. The [rebuilt VSIX](benchmarks/raw/vsix-picker-acceptance-windows-20261129.json) passed fresh installation. The latest Windows archive repeated the [guarded repair across CLI, Studio, MCP, VS Code and Docker](benchmarks/raw/repair-all-interface-parity-cf179ab-windows-wsl-20261129.json).
- The [latest diagnostic recheck](benchmarks/raw/detection-regression-cf179ab-20261129.json) reproduced the earlier inventory and metrics across all eight suites, including both CW004 exit-2 results. The [retrospective audit](benchmarks/raw/frozen-family-audit-9047a20-20261128.json) identifies 43 families across 106 frozen rows.
- The incremental resolver uses the cached topological order when the graph, key set and work budget permit. It matched a full rebuild in all 60 pairs on [Windows](benchmarks/raw/incremental-density-windows-20261129-cached-order.json) and [Ubuntu-D](benchmarks/raw/incremental-density-linux-20261129-cached-order.json). Some shared edits still trail full resolution.

## Open gates

- The original and follow-up CW004 evaluations still fail their frozen gates. The [original CW009 holdout](benchmarks/raw/unused-source-holdout-windows-native-20261129.json) recorded two false candidates in seven scored rows. Both fixed Compose builds reproduced four expected candidates and zero false candidates in the [Windows](benchmarks/raw/unused-source-regression-cf179ab-windows-native-20261129.json) and [Ubuntu-D](benchmarks/raw/unused-source-regression-cf179ab-windows-wsl-20261129.json) post-fix runs. A new independent split remains open.
- Manual assistive-technology review, native macOS/Linux file pickers, and broader independently split evaluation remain open. See [known issues](KNOWN_ISSUES.md) and the [experiment ledger](benchmarks/README.md).
- Formal publication requires separate owner approval under AGENTS.md §13 after release acceptance.

Run `python scripts/check.py` for the core gate. Follow the commands in [TASKS.md](TASKS.md) to rerun the browser, editor and package checks. Keep the exact binary and reference versions with each new receipt.
