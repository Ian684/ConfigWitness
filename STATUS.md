# Status

ConfigWitness is a tested development build. V1.0 acceptance is open. The [acceptance ledger](docs/acceptance.md), [tasks](TASKS.md) and [verification history](docs/verification-history.md) link to the full evidence.

## Latest verified results

- CW-P2-20 records host dependencies on effective bare Compose environment entries and resolved port declarations. Four graph tests failed before the change. The Windows offline release build, all 73 pinned Compose cases and the full Rust and schema gate passed afterward.

- [Four-platform packaging](https://github.com/Ian684/ConfigWitness/actions/runs/46164022376) at `21997a1` verified Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel. Each archive passed five fixture and SDK quickstarts, 17 local document links and the authenticated Studio demo with byte-identical bundled JavaScript. The four archives and the installed-verified VSIX at `855abdf` match `dist/verified-sdk-21997a1/SHA256SUMS`. The exact Linux archive also passed on [loopback-only networking](benchmarks/raw/offline-studio-linux-21997a1-20261129.json).
- [Native checks at `28f6dfa`](https://github.com/Ian684/ConfigWitness/actions/runs/46165292199) passed on Windows, Ubuntu and both Mac architectures after the Chromium startup update. The matrix exercises the ten React views, Dagre layout, shared evidence inspector, two mobile widths and keyboard controls.
- [Hosted VS Code tests](https://github.com/Ian684/ConfigWitness/actions/runs/46164349528) passed on Windows, Ubuntu and both Mac architectures. The [Windows native-picker check](benchmarks/raw/vscode-native-picker-windows-20261128.json) verified cancel, select and save. The [rebuilt VSIX](benchmarks/raw/vsix-picker-acceptance-windows-20261129.json) passed fresh installation and the [guarded repair across CLI, Studio, MCP, VS Code and Docker](benchmarks/raw/repair-all-interface-parity-855abdf-windows-wsl-20261129.json).
- [Windows reference checks](benchmarks/raw/e01-oracle-matrix-windows-20261129.json) passed 282 tests with no skips. The [latest diagnostic recheck](benchmarks/raw/detection-regression-28f6dfa-20261129.json) reproduced the earlier results across all eight suites, including both CW004 exit-2 results. The [retrospective audit](benchmarks/raw/frozen-family-audit-9047a20-20261128.json) identifies 43 families across 106 frozen rows.
- The incremental resolver uses the cached topological order when the graph, key set and work budget permit. It matched a full rebuild in all 60 pairs on [Windows](benchmarks/raw/incremental-density-windows-20261129-cached-order.json) and [Ubuntu-D](benchmarks/raw/incremental-density-linux-20261129-cached-order.json). Some shared edits still trail full resolution.

## Open gates

- The original and follow-up CW004 evaluations still fail their frozen gates. Both reference builds in the [original CW009 holdout](benchmarks/raw/unused-source-holdout-windows-native-20261129.json) agreed on two false candidates in seven scored rows. The next check reruns those cases as a post-fix regression and preserves the original labels and receipts.
- Manual assistive-technology review, native macOS/Linux file pickers, and broader independently split evaluation remain open. See [known issues](KNOWN_ISSUES.md) and the [experiment ledger](benchmarks/README.md).
- The current third-party notice draft is in `dist/notice-review-dagre-20261128`. The project license and publishing a formal release require owner approval under AGENTS.md §13.

Run `python scripts/check.py` for the core gate. Follow the commands in [TASKS.md](TASKS.md) to rerun the browser, editor and package checks. Keep the exact binary and reference versions with each new receipt.
