# Frozen multi-rule holdout

These project-authored synthetic cases isolate cache namespace equality (CW005), supported queue payload formats with a compatibility alternative (CW006), and an encoding and framing contract (CW007). Labels mean exactly the declared setting relationship at `docker compose config` time. They do not assert service reachability, application execution or an observed production failure.

The Ubuntu Compose reference is pinned to `2.40.3+ds1-0ubuntu1~24.04.1`. Render the fixture with the supplied synthetic inputs and evaluate the contracts on the rendered service environment without querying ConfigWitness. The namespace fixture containing an undeclared variable is outside the supported subset. Its label records the reference's empty-string substitution, while the scanner is expected to retain uncertainty.

The key-only baseline checks whether a setting name appears anywhere. The regex baseline extracts strings from the fixture and compares the resulting flat map, using the last value for duplicate names. Score all available cases, and report supported-case and per-family metrics separately. A reference disagreement makes the complete gate incomplete. Precision and recall thresholds are unchanged at 0.90 and 0.80 on the supported agreed cases, with unknown rates and exact candidate source evidence reported alongside them.

Keep the labels and fixture families fixed after the first measurement. These cases remain synthetic and separate from prior port, required-read and profile fixtures. They represent a bounded holdout, with no claim of generalization across real projects.
