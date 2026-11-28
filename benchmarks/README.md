
# Evaluation receipts

All fixtures are synthetic. The raw files retain the matched binary hashes and available environment details. Results describe these runs.

| Experiment | Status | Evidence or remaining comparison |
|---|---|---|
| E01 | VERIFIED for documented cases | 49 static CPython, dotenv, Pydantic and Compose reference cases, plus an isolated Docker Engine fixture. Additional unsupported cases retain explicit limits. |
| E02 | PARTIAL | In 8 supported CW001 cases, the CIR detected 3 defects with no false positives. Across all 11 cases, CIR recall was 0.50 and the unknown rate was 3/11. The file includes key-only and regex baselines. Separate regression suites contain ten CW002 cases against pinned Pydantic Settings and twenty-three CW003–CW005 and CW009 cases against pinned Compose. These regression cases count as conformance evidence. Broader independent holdout acceptance is open. |
| E03 | PARTIAL | Real Git tests cover comments, values, rename, binary status, and downstream paths. The complete impact-coverage benchmark is open. |
| E04 | VERIFIED for the bounded oracle | 96 full and sliced computations matched independent Python enumeration. The broader SMT and scaling comparison is open. |
| E05 | PARTIAL | One cost-2 witness independently reproduced the failure. Multi-family witness-size and replay comparisons are open. |
| E06 | PARTIAL | The targeted patch passed Git's check, preserved the protected setting, and passed the independent runtime check. Naive repair and multi-family comparisons are open. |
| E07 | DEFERRED | Scope and guard behavior have fixtures. A complete controlled ablation is pending. |
| E08 | PARTIAL | The packaged Windows x64 executable's 1k and 10k scans had median times of 17.9 ms and 95.9 ms, with five repetitions per size. At 10k keys the sampled peak was 43.7 MB. Density and incremental performance remain open. |
| E09 | PARTIAL | Seeded bounds tests, malformed input, source secrecy, local session controls and path isolation have executable checks. The lockfile has an OSV receipt. A longer fuzz campaign remains open. |
| E10 | PARTIAL | Isolated Windows and Linux installs, disconnected Linux smoke, browser API parity, and a real VS Code fixture passed. Full macOS and observed usability measurements remain open. |

Raw receipts include [packaged build timing](raw/windows-x64-packaged-20261128.json), [earlier scan and solver timing](raw/windows-x64-20261128.json), [CW001 quality](raw/cw001-holdout-windows-20261128.json), [independent finite-domain oracle](raw/solver-oracle-windows-expanded-20261128.json), [repair replay](raw/repair-replay-windows-wsl-20261128.json), and [lockfile advisory lookup](raw/dependency-audit-20261128.json).

```console
python benchmarks/scripts/run.py --binary <release-executable> --out <new-receipt.json>
python benchmarks/scripts/holdout.py --binary <release-executable> --out <new-receipt.json>
python benchmarks/scripts/solver_oracle.py --binary <release-executable> --out <new-receipt.json>
```
