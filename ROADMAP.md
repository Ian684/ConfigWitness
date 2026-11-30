# Roadmap

The phase gates and acceptance thresholds are defined in AGENTS.md §§10–13.

| Phases | Deliverable |
|---|---|
| P0 ✓ | Local environment inventory, pinned reference plan, safety model and initial prior art |
| P1 ✓ | Typed configuration IR and offline CLI foundation verified locally on Windows |
| P2 ✓ | Documented static subset, structural spans, pinned reference checks and isolated Docker fixture |
| P3 ✓ | Precedence, provenance, impact, incremental core and CLI verified for the supported subset |
| P4 ✓ for the synthetic subset | Git comparison, typed diagnostics, SARIF and reference checks verified. Every rule family has at least one prospective frozen set, and all of them pass together in the release matrix. CW010 also reads JUnit reports. A real-project corpus remains open. |
| P5 partial | Finite-domain search, verification and CLI fixtures passed. Broader oracle and benchmark remain open |
| P6 ✓ | Supported sample patch, stale check, backup and independent replay before/after repair |
| P7 ✓ | Windows and Ubuntu-D offline install, CLI quickstart and redacted reports |
| P8 ✓ | The ten React views, shared inspector, keyboard controls, accessibility tree and mobile layouts passed automated acceptance. The archived Axum demo passes with loopback-only networking. |
| P9 ✓ | Installed VSIX workflows, MCP, SDK smoke and GitHub Actions verified. All four hosted editors passed the built-in picker. Windows, Ubuntu and both Mac architectures passed native dialogs. |
| P10 partial | Solver, bounded SMT, Git semantic diff and paired scalability results recorded. The historical inventory covers 106 frozen rows across 43 recorded families. Ian684 accepted the passing prospective CW004 set. A fresh CW009 blind set identified two missing source relationships, and the verified post-fix results resolve both. Six prospective CW002 cases passed across three Windows source-selection families. Broader independent coverage remains open. On 2026-11-30, new prospective sets for CW001, CW003, CW005–CW007 and CW008 were frozen and run, and one release matrix reran all 32 set and reference combinations as expected. |
| P11 partial | The `286005b` hosted Windows x64, Ubuntu x64, macOS ARM64 and macOS Intel development archives passed five shipped-fixture and SDK quickstarts each. The hosted Linux archive passed Studio and repair replay in a loopback-only namespace. MIT and bundled notices were verified. Full release acceptance and publication approval remain open. |
