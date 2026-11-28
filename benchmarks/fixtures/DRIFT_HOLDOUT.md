# Frozen CW008 cross-scenario drift evaluation

The 12 project-authored synthetic cases cover declared mappings across owners and scopes, directed allowances, exact literal identity, and unavailable evidence. The experiment covers the static service and container environment within explicit Compose configurations. All images are placeholders. Data licensing follows the project release decision.

Commit the cases, outcome labels and this protocol before evaluating with ConfigWitness. The independent oracle renders each side using the pinned Ubuntu Compose 2.40.3 package and compares the mapped scalar values under the declared policy. Every field in these fixtures comes from an explicit service environment. Treat an absent service or field as unavailable. The classified rotation has an independently observed mismatch and an expected inconclusive scanner result.

The key-only baseline checks for each declared name anywhere on its corresponding side. The regex baseline extracts literal environment values into one flat map per side and then applies the allowance. Compute precision, recall, F1 and unknown rate over the supported binary labels. Keep the 0.90 precision and 0.80 recall targets. Report the same metrics by family where defined, preserve unknown cases and deviations in the raw output, and check that proven drift points to both mapped locations.
