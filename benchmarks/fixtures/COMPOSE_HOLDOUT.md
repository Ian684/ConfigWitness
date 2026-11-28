# Compose CW004 holdout protocol

The fixture locks 16 synthetic cases before measurement. Published port selection, environment file selection and profile name selection form separate families. The earlier CW004 regression suite exercised interpolation in service environment values. The holdout extends the same rule to other Compose fields.

Each case runs in a fresh workspace. The scenario explicitly declares host inputs present or missing unless the case marks them undisclosed. Compose runs its static config command with the fixture inputs in a clean environment. An official error counts as a reference defect only if it contains the fixed marker "cw-reference-required". A successful command counts as clear. Other errors and timeouts remain evaluation failures. Cases with a reference defect expect CW004 to point into the relevant Compose scalar. The diagnostic should omit the marker.

The key-presence baseline treats all mentioned names as required and checks only explicit host values. The flat regex baseline also accepts a matching service environment name as a declaration. Both ignore expression operators and empty-value semantics. Precision and recall use proven product findings as positive predictions. Inconclusive results on true defects count as misses. Report all rows and separately evaluate the predeclared supported cases and each family. Apply the repository targets of at least 90% precision and 80% recall to supported cases. Keep the frozen labels and retain results that miss a threshold.

The fixture and labels are synthetic evaluation data. Public licensing remains part of the repository release decision.
