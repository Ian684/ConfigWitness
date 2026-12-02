
# Changelog

## 0.1.3

- Release fix: the v0.1.2 release build stopped because `docs/release-notes-v0.1.2.md` did not exist. 0.1.3 adds release notes, and the release workflow falls back to the version's CHANGELOG section when no notes file exists. The analysis code is unchanged since 0.1.1.

## 0.1.2

- Release fix: the release archives now include `docs/REAL_PROJECTS.md`, which the README links to. The v0.1.1 release build failed its link check, so no v0.1.1 archives were published; crates.io 0.1.1 has the same code as 0.1.2.

## 0.1.1

- First evaluation on real projects: 15 public projects with Compose and env files, every finding checked by hand ([report](docs/REAL_PROJECTS.md)). The first run found no real defect and 75 false positives, and the main Compose file of 6 projects was not modelled at all.
- Compose: YAML anchors, aliases and merge keys are expanded with the precedence of pinned Compose 2.40.3, with a bounded expansion. A plain boolean or non-integer number makes only its binding Unknown, not the whole file. Container names with dots, dashes and slashes are accepted (ADR-040).
- CW009 abstains when a Compose file in the workspace could not be modelled, and does not report variables that Compose reads itself (`COMPOSE_*`, `DOCKER_HOST`, …). On the real projects, false positives went from 75 to 0 and modelled dependencies from 132 to 498.
- Published to crates.io: `cargo install confsequence`. The crates embed copies of the files they include (`scripts/sync-crate-assets.py`, checked by `scripts/check.py`).

## 0.1.0 preview

- Added a release workflow that builds the four native archives and the VS Code extension and publishes a GitHub pre-release when a version tag is pushed.
- Rewrote the README for first-time readers and added design notes, an evidence page and a usage guide.
- Renamed the project from ConfigWitness to Confsequence. The executable is `confsequence`, the extension is `confsequence-dev.confsequence`, and output schema versions use the `confsequence-` prefix. Inputs with the previous `configwitness-` prefix are still accepted.
- Text scan output, `explain` and HTML/Markdown reports name each finding's keys and source lines and use the JSON status names. Studio finding buttons include key names, and downloads and opened evidence are announced to screen readers.
- Read CW010 test observations from a JUnit XML report with `coverage --junit`. Expected pytest failures and unmappable test identifiers keep coverage gaps inconclusive.
- Added a versioned configuration IR, bounded static parsers, scoped precedence, provenance, and dependency slicing.
- Added read-only working-tree analysis, committed-revision comparison, typed findings, finite-domain witnesses, sample repair preview, and redacted reports.
- Added an opt-in synthetic replay, loopback Studio, read-only MCP, VS Code integration, and SDK examples.
- Added a redacted source file tree in Studio, independent draft comparisons, and CLI conversion of downloaded drafts.
- Improved Python decimal-string conversion and modeled Pydantic process overrides for supported strings, integers, and booleans. Diagnostics retain the selected metadata source.
- Preserved unknown Compose service inputs and validated required variables in nested Compose operands.
- Report env file coverage from the read and expansion result, including expansion limit failures.
- Preserve uncertainty about published ports when the host input has not been declared.
- Keep profile activation and env-file selection uncertain when their host inputs are undisclosed.
- Resolve global Dockerfile ARG defaults when a stage redeclares the argument.
- Resolve Pydantic exact-case ASCII aliases against the Windows environment snapshot while retaining the original metadata source.
- Recognize Unicode 15.0 decimal digits and enforce CPython's default digit limit for bare Python integer casts.
- Resolve Pydantic integer overrides with zero fractional digits while preserving exact bounds and metadata provenance.
- Resolve literal Pydantic scalar unions with `None` and keep unmodeled explicit environment overrides inconclusive.
- Align 64-bit JSON Schema bounds with Rust and preserve large integers in Studio domain inputs, witnesses and JSON report downloads.
- Retain signed decimal Python constants and digit separators in defaults and Pydantic bounds.
- Use Axum for the loopback Studio API with bounded HTTP/1 requests.
- Build and embed Studio with Vite. Navigation and overview metrics use typed React components.
- Verified development binaries on Windows x64, Ubuntu x64, and macOS ARM64. Full V1 acceptance remains open.
