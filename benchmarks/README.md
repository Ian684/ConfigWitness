
# Evaluation receipts

All fixtures are synthetic. The raw files retain the matched binary hashes and available environment details. Results describe these runs.

| Experiment | Status | Evidence or remaining comparison |
|---|---|---|
| E01 | VERIFIED for documented cases | 49 static CPython, dotenv, Pydantic and Compose reference cases, plus an isolated Docker Engine fixture. Additional unsupported cases retain explicit limits. |
| E02 | PARTIAL | In 8 supported CW001 cases, the CIR detected 3 defects with no false positives. Across all 11 cases, CIR recall was 0.50 and the unknown rate was 3/11. The file includes key-only and regex baselines. Separate regression suites contain ten CW002 cases against pinned Pydantic Settings and thirty-two CW003–CW007 and CW009 cases against pinned Compose. These regression cases count as conformance evidence. Broader independent holdout acceptance is open. |
| E03 | PARTIAL | A six-case Git benchmark passed all 60 paired platform observations for effective changes and downstream paths. Wider repository and adapter coverage remains open. |
| E04 | VERIFIED for the bounded oracle | 96 integer/boolean computations and 48 additional predicate computations matched independent Python enumeration. The latter covered missing, null, empty values, string membership, infeasible assumptions and equal-cost witnesses. The broader SMT and scaling comparison is open. |
| E05 | PARTIAL | One cost-2 witness independently reproduced the failure. Multi-family witness-size and replay comparisons are open. |
| E06 | PARTIAL | The targeted patch passed Git's check, preserved the protected setting, and passed the independent runtime check. Naive repair and multi-family comparisons are open. |
| E07 | VERIFIED for controlled fixtures | The resolver and report experiment measures scope and source attribution. Five isolated solver binaries measure satisfied-subtree pruning and complete-witness verification. |
| E08 | PARTIAL | The Windows release build scanned 100, 1k and 10k keys at two dependency densities. All 30 runs matched the independently generated scoped values and graph. At 10k keys, median wall time was 89.9 ms at one reference per binding and 156.0 ms at six. The denser case used at most 41.3 MiB sampled peak working set. Sixty paired core resolver runs also matched before and after the affected-closure optimization. |
| E09 | PARTIAL | Seeded bounds tests, malformed input, source secrecy, local session controls and path isolation have executable checks. The lockfile has an OSV receipt. A longer fuzz campaign remains open. |
| E10 | PARTIAL | Fresh native Windows and Linux archives passed five extractions each. Median time from extraction through a verified first diagnostic was 283 ms on Windows and 94 ms on isolated Linux. Browser parity and a real VS Code fixture also passed. Native macOS and observed human usability remain open. |

Raw receipts include [packaged build timing](raw/windows-x64-packaged-20261128.json), [earlier scan and solver timing](raw/windows-x64-20261128.json), [CW001 quality](raw/cw001-holdout-windows-20261128.json), [independent finite-domain oracle](raw/solver-oracle-windows-expanded-20261128.json), [repair replay](raw/repair-replay-windows-wsl-20261128.json), and [lockfile advisory lookup](raw/dependency-audit-20261128.json).

The new CW004 holdout contains 16 frozen Compose cases. In the 12 supported cases where the reference agreed with the frozen label, the scanner detected seven defects with no false positives. Two clean cases stayed inconclusive because the scan still reported incomplete environment-file coverage. The thirteenth supported case disagreed with its frozen label. The pinned Compose build rejected the nested profile fallback even with the outer alias set. The scanner produced no CW004 in that case. The evaluator exited 2, so the complete holdout gate remains open. The initial run used text offsets to check byte spans. The second run uses file bytes with the same labels and binary. [Frozen protocol](fixtures/COMPOSE_HOLDOUT.md) · [Initial raw receipt](raw/compose-cw004-holdout-windows-20261128.json) · [Byte-offset receipt](raw/compose-cw004-holdout-windows-20261128-byte-offsets.json)

E03 compares six synthetic Git pairs with hand-labeled scoped values and paths. A changed-file baseline called all six edits effective, including a comment and an assignment reorder, and matched four of the six labels. ConfigWitness matched the complete expected value changes in all 30 Windows and 30 Ubuntu-D observations. A changed fallback reached the API service and container environment only when selected. The same-named worker setting and the internal port target stayed unchanged when just the published port changed. Git working trees remained clean. Timings include CLI startup and local Git subprocesses. [Windows receipt](raw/semantic-diff-windows-20261128.json) · [Ubuntu-D receipt](raw/semantic-diff-linux-20261128.json)

The density benchmark keeps host, service and runtime key counts fixed while varying references per Compose binding. It verifies every scoped value and graph edge outside the timed subprocess. Sample counts are five per workload, so nearest-rank p95 is the largest observed time. The initial generator emitted literal text instead of interpolations. The exact-match check caught all 30 failures, and the failure receipt remains available. [Initial generator run](raw/dependency-density-windows-20261128.json) · [Verified density run](raw/dependency-density-windows-20261128-verified.json)

The paired incremental benchmark compares complete serialized core results after each edit. Its 60 pairs matched at three graph sizes, two dependency densities and two edit reaches. Incremental evaluation touched two keys for a local edit and 3,334 for a shared edit in the 10k-key graph. It was slower by median in all twelve measured workloads. In the densest 10k-key case, full and incremental local edit medians were 141.8 ms and 166.5 ms. This measurement excludes parsing and does not measure memory per strategy. [Paired timing receipt](raw/incremental-density-windows-20261128.json)

Reusing the previous dependency index and comparing keys in order when possible reduced the median of the densest 10k-key incremental local edit from 172.0 ms in the repeated baseline to 134.3 ms. Full resolution measured 143.8 ms against the updated binary. Shared edits still took longer incrementally than with full resolution in the same updated run. All 60 pairs matched in both recorded runs. The binary hashes distinguish the baseline executable from the optimized worktree build. [Repeated baseline](raw/incremental-density-windows-20261128-baseline-repeat.json) · [Reused-index run](raw/incremental-density-windows-20261128-reused-index.json)

The E07 report experiment repeats six hand-labeled scenarios five times per variant. With scope removed at resolver input, status accuracy fell from 6/6 to 4/6. One false positive and one missed defect came from host and service keys colliding. Removing source lists from the report projection preserved 6/6 statuses and reduced exact attribution from 6/6 to 0/6. This measures the report projection; precedence resolution still ran. [Scope and provenance receipt](raw/report-ablation-windows-20261128.json)

The E07 solver experiment builds each variant from a temporary archive of the same commit. The guarded UNSAT fixture used 29 nodes with satisfied-subtree pruning and 16,385 with that check removed. The witness fixture independently evaluates assignments after search. The full verifier returned `verification_failed` in all five runs with a projected key deliberately omitted. Removing the verifier allowed an incomplete SAT witness in all five corresponding runs. The unmodified witness case returned valid assignments with both builds. The clock samples include CLI startup and five measurements per case, with large outliers. They do not establish a verification-time difference. [Solver receipt](raw/solver-ablation-windows-20261128-verified.json) · [First build failure](raw/solver-ablation-windows-20261128.json) · [Second build failure](raw/solver-ablation-windows-20261128-sdk.json)

The quickstart clock starts before archive extraction, includes the platform check and demo, and stops at the first verified source-backed scan finding. Witness search also completes after the timed milestone. Each run starts in a fresh directory with a minimal child environment. The Linux receipt verified that its namespace contained only loopback. The Windows receipt measures the local CLI without enforcing network isolation. These times are automated workflow measurements. [Windows receipt](raw/archive-quickstart-windows-20261128.json) · [Linux receipt](raw/archive-quickstart-linux-20261128.json)

```console
python benchmarks/scripts/run.py --binary <release-executable> --out <new-receipt.json>
python benchmarks/scripts/holdout.py --binary <release-executable> --out <new-receipt.json>
python benchmarks/scripts/compose_holdout.py --binary <release-executable> --wsl-distro Ubuntu-D --out <new-receipt.json>
python benchmarks/scripts/semantic_diff.py --binary <release-executable> --out <new-receipt.json>
python benchmarks/scripts/dependency_density.py --binary <release-executable> --out <new-receipt.json>
cargo build --release --locked --offline -p configwitness-core --example dependency_updates
python benchmarks/scripts/incremental_density.py --binary <target/release/examples/dependency_updates> --out <new-receipt.json>
python benchmarks/scripts/solver_oracle.py --binary <release-executable> --out <new-receipt.json>
python benchmarks/scripts/solver_predicate_oracle.py --binary <release-executable> --out <new-receipt.json>
cargo build --release --locked --offline -p configwitness-core --example report_ablation
python benchmarks/scripts/report_ablation.py --binary <example-executable> --out <new-receipt.json>
python benchmarks/scripts/solver_ablation.py --out <new-receipt.json>
python benchmarks/scripts/archive_quickstart.py --archive <development-archive> --out <new-receipt.json>
```
