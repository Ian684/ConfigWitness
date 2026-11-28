# CIR v1 foundation

The checked-in demo fixture is a hand-authored CIR example, paired with synthetic source and scenario. The current foundation carries relative coordinates, scoped key identities, scalar states, evidence class, adapter version and precedence-rule identity. Expressions, predicates, consumers and graph edges still depend on later phase work.

Deserialization uses closed wire shapes and rejects unknown schema versions. Source span byte ranges are half-open and must be ordered. JSON Schema describes the shape and numeric bounds. Ordering of offsets and the UTF-8 byte budget for paths are runtime invariants. JSON integers must use integer syntax on the wire to survive typed Rust deserialization. For repository root and revision selection, use the scenario only after resolving paths under the user-selected workspace.

Sensitive adapter inputs must become a fieldless symbolic marker before they enter public values. Public string scalars are for already-classified non-secret data. The demo contract test checks that the redacted example has no payload.
