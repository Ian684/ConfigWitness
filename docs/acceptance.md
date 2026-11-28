
# Development acceptance

This ledger records the local ConfigWitness 0.1.0 development build on 2026-11-28. V1.0 acceptance remains open.

| Deliverable | Status | Evidence |
|---|---|---|
| Scoped static configuration analysis | VERIFIED | Working-tree scanner, committed snapshot comparison, scoped key resolution, and declared container-to-Python sources. Pinned reference checks cover the documented static subset. |
| Rule and evidence reports | VERIFIED | Typed rules, explicit scenario comparisons and coverage evidence. Actual CLI-generated SARIF passed the official OASIS validator. |
| Finite-domain witness | VERIFIED | Independent enumeration matched 96 queries, including 48 SAT, 16 UNSAT and 32 unknown outcomes. |
| Sample repair and replay | VERIFIED | A real Git comparison found a new CW006. The preview patch passed Git's check. An isolated Docker fixture reproduced the failure and accepted the verified repair. |
| CLI packaging | VERIFIED | Windows x64 ZIP and Linux x64 tarball. Extracted binaries ran doctor, demo and witness search. The Linux test used an isolated network namespace. |
| Studio | PARTIAL | Real loopback API and browser checks for demo, source, graph, committed diff, witness, scenario drift, repair preview, recorded benchmarks and reports. API fixtures also verified opt-in apply and replay. Full ten-page visual QA and physical worker cancellation remain open. |
| VS Code and MCP | PARTIAL | Local VSIX ran in VS Code 1.148.0 and showed a real CLI finding. MCP stdio handshake, allowlist and selected tools passed. Additional IDE flows and hosted Actions remain unverified. |
| Full experimental evaluation | PARTIAL | Focused CW001 comparison, finite-domain oracle, 1k and 10k scan timings, and synthetic repair replay. See the experiment ledger. |
| macOS and publication | BLOCKED | A native macOS runner and publication/license approval are unavailable in this development session. |

## Product and engineering evidence

The tested workflow connects source evidence, effective Git changes, verified counterexamples and repair. A selected scenario declares container-to-process links so identically named settings can remain independent. A single Rust core powers CLI, browser API, MCP and editor integration. The work in this session used one development agent and no external AI API.

The README presents a real terminal trace. Local packages, checksums, an English quickstart and a Traditional Chinese guide are available. There is no measured public adoption. Availability and coverage are summarized in the support and task ledgers.

- [Experiment ledger](../benchmarks/README.md)
- [Related tools and research](research/RELATED_WORK.md)
- [Known issues](../KNOWN_ISSUES.md)
- [Resumption status](../STATUS.md)
