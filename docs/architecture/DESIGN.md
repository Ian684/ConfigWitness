# Architecture

One Rust core crate owns the typed model and pure analysis. A separate Rust CLI consumes the core. Keep parser, resolver, graph, rule evaluator, solver and reporting boundaries as modules until a demonstrated need to split them. Surface reuse through one backend later for Studio, MCP and the extension, with execution separated from analysis.

Redact at model construction. Export versioned data with closed shapes, sorted maps, explicit relative spans and scoped key identities. Reject unsupported schema versions. The first solver runs offline in Rust. Source-aware slicing must validate witnesses in the full model and preserve Unknown on an inconclusive proof.

Compiler tests use independent fixtures and known outcomes. The adapter test plan is linked from the support matrix. Fuzz and scale tests exercise the same library API. Cross-platform CI mirrors local checks. Python oracle and frontend are introduced when their respective features arrive.

[Reference semantics](../semantics/SUPPORT.md) · [Research comparisons](../research/RELATED_WORK.md) · [Threat model](../../SECURITY.md)
