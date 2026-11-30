# CW001 unsupported-shape boundary evaluation

This set checks that Python shapes outside the documented model fail closed. Freeze the cases, synthetic source and evaluator in one commit before executing either reference or scanner.

The six families come from the unsupported list in `KNOWN_ISSUES.md` and `docs/semantics/SUPPORT.md`: a guard passed as a function argument, a call under a condition, a decorated function, a computed key, a non-literal default and a function-global import. Each family has one case where CPython 3.12.10 raises the registered `KeyError` and one case where it exits cleanly. The reference run uses the same isolated process and declared environment as [set 1](PYTHON_GUARD_RELEASE_1.md).

ConfigWitness scans the same source and process snapshot. The scanner outcome for a case is:

- `defect` when a proven CW001 points at the registered line and contains the missing key bytes,
- `false_proven` for any other proven CW001,
- `unknown` when a CW001 is inconclusive or the scan reports `unsupported_source` for `app.py`,
- `clear` otherwise.

A case passes when the reference matches the frozen label, the scan exits 0, and the outcome is `defect` on a defect case or `unknown` on either case. `clear` fails on both cases, because a clear result for an unsupported shape claims coverage the model does not have. Retain the first result. Report pass counts per family and how many defect cases were silently cleared.
