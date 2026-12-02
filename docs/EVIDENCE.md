# Evidence

This page collects the measured results behind the README. Every number links to the raw receipt that produced it. The [experiment ledger](../benchmarks/README.md) has the full E01–E10 table with rerun commands, and the [task log](../TASKS.md) records each step with its command and outcome.

## How the evaluations were run

- **Synthetic, project-authored data.** Each case records its source, oracle and license. Separately, a [real-project evaluation](REAL_PROJECTS.md) scanned 15 public projects on 2026-11-30 and triaged every finding by hand.
- **Frozen before the first run.** Each evaluation set was committed to Git before Confsequence or the reference ran on it. The evaluator refuses to run if the frozen files have changed.
- **Independent oracles.** Labels are checked by the pinned reference implementation, such as `docker compose config`, CPython, Pydantic Settings or independent enumeration. They never come from Confsequence's own output.
- **First results are kept.** When a first run failed, the receipt stays in the repository next to the later fix, and the fix is counted as a regression check, not as a blind result.
- **Baselines.** Most sets compare against a name-only check and a regex check that ignores semantics.

## Detection quality by rule family (E02)

| Rule | Set | First result | Receipt |
|---|---|---|---|
| CW001 required setting | Python guards, set 1 (12 cases) | 8/12, recall 0.5; module defaults and direct calls were then added | [blind](../benchmarks/raw/python-guard-release-1-b64420f-blind-windows-20261129.json) · [after fix](../benchmarks/raw/python-guard-release-1-direct-call-regression-windows-20261129.json) |
| CW001 | Python guards, set 2 (12 cases, new families) | 12/12; precision and recall 1.0, regex precision 0.6 | [receipt](../benchmarks/raw/python-guard-release-2-blind-c06cc20-windows-20261130.json) |
| CW001 | Unsupported shapes (12 cases) | 12/12 Unknown, no silent clears | [receipt](../benchmarks/raw/python-guard-boundary-1-blind-8507c50-windows-20261130.json) |
| CW002 type or format | Windows settings sources (6 cases) | 6/6 | [receipt](../benchmarks/raw/settings-platform-release-1-b6a4061-windows-20261129.json) |
| CW003 overridden setting | Precedence, release set (8 cases) | 8/8 on Windows and Linux Compose | [Windows](../benchmarks/raw/cw003-precedence-release-1-5c78cc9-windows-first-20261130.xml) · [Linux](../benchmarks/raw/cw003-precedence-release-1-5c78cc9-wsl-first-20261130.xml) |
| CW004 unresolved reference | Release candidate (11 cases) | 3 defects, 4 legal, 4 expected Unknown | [Windows](../benchmarks/raw/cw004-release-candidate-39611a4-native-20261129.json) · [Linux](../benchmarks/raw/cw004-release-candidate-39611a4-wsl-20261129.json) |
| CW005–CW007 contracts | Six value routes (14 cases) | Recall 0.67, caused by an evaluator bug (wrong owner on host inputs). After the fix, precision and recall 1.0; regex F1 0.25 | [first](../benchmarks/raw/contract-release-1-f750d11-native-first-20261130.json) · [corrected](../benchmarks/raw/contract-release-1-fe6826c-native-corrected-20261130.json) |
| CW008 drift | Two scenarios (12 cases) | 12/12; regex precision 0.71 | [Windows](../benchmarks/raw/drift-release-1-f2c0623-native-first-20261130.json) · [Linux](../benchmarks/raw/drift-release-1-f2c0623-wsl-first-20261130.json) |
| CW009 possibly unused | Release set 1 | Two false candidates, then fixed | [blind](../benchmarks/raw/cw009-release-1-a09a0c4-blind-native-20261129.json) · [after fix](../benchmarks/raw/cw009-release-1-286005b-postfix-native-20261129.json) |
| CW010 coverage | Named plans and a real pytest JUnit report | Matches unittest and an independent XML reading | [ledger](../benchmarks/README.md) |

A single [release matrix](../benchmarks/raw/release-matrix-rename-20261130/matrix.json) reruns every frozen set against one binary and both Compose references. All 32 runs match. The two oldest CW004 sets keep a documented exit 2, because one frozen label disagrees with the reference.

## Semantics, solver and repair

- **Reference conformance (E01).** 289 tests compare adapters with pinned CPython, python-dotenv, Pydantic Settings and Compose, including an isolated Docker Engine. [Receipt](../benchmarks/raw/cw009-provenance-verification-286005b-20261129.json)
- **Solver (E04).** 96 integer and Boolean results and 48 predicate results match independent enumeration. Z3 agrees on 48 inputs and confirms the optimal cost on all 24 satisfiable ones. [Oracle](../benchmarks/raw/solver-oracle-windows-expanded-20261128.json) · [Z3](../benchmarks/raw/solver-predicate-smt-windows-20261128.json)
- **Witness and repair (E05, E06).** In three runtime policies, independent enumeration proved optimal costs of 2, 1 and 1. Replays through pinned Compose and a separate Python app confirmed the failures. Two repairs passed the application and protected checks. The third case was correctly refused because the only allowed edit broke a protected rule. [Receipt](../benchmarks/raw/runtime-policy-release-1-windows-20261129.json)
- **Ablation (E07).** Removing scope dropped status accuracy from 6/6 to 4/6, because host and service keys collided. Removing provenance dropped exact source attribution from 6/6 to 0/6. [Receipt](../benchmarks/raw/report-ablation-windows-20261128.json)

## Performance and robustness

- **Scale (E08).** At 10,000 keys with dense dependencies, the median full scan took 178 ms on Windows and 171 ms on Linux, with five samples per workload. Both are within the 1k/10k time and memory goals. [Windows](../benchmarks/raw/density-package-286005b-windows-20261129.json) · [Linux](../benchmarks/raw/density-package-286005b-linux-20261129.json)
- **Robustness (E09).** 800,000 deterministic mutations across eight parsers kept every source span inside its input. 39 control, redaction and strict-coverage checks passed on each platform. [Mutation receipt](../benchmarks/raw/parser-mutation-junit-386197e-windows-20261130.json)

## Packaging and usability

- Four native archives (Windows x64, Linux x64, macOS ARM64 and Intel) are built and smoke-tested on GitHub Actions. The VS Code extension passes on all four editors, including native file dialogs.
- **Usability (E10).** An agent-operated keyboard walkthrough of the CLI and Studio found and fixed seven issues. A screen-reader pass with NVDA was attempted and blocked by the Windows foreground lock. No human study was run. [Walkthrough](../benchmarks/raw/usability-agent-walkthrough-20261130.json) · [NVDA attempt](../benchmarks/raw/screen-reader-attempt-nvda-20261130.json)
