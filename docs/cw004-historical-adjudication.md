# CW004 historical evaluation adjudication

The Windows upstream Compose 2.40.3 executable and the pinned Ubuntu-D build both reproduced the same three disagreements against the packaged ConfigWitness CLI from `bc0315e`. The original and follow-up suites each exited with code 2 on both references. Both suites met the supported-case precision and recall thresholds and retained all expected spans for reference defects. This is a diagnostic review of known cases. [Receipt](../benchmarks/raw/cw004-historical-adjudication-bc0315e-20261129.json)

| Historical case | Frozen expectation | New observation | Disposition |
|---|---|---|---|
| `profile-alias-short-circuits` | Compose accepts an alias despite the missing nested required input. | Both reference builds reject the missing `PROFILE_MAIN`. The scanner agrees and reports the original source span. | The frozen reference label disagrees with the pinned engines. Preserve the historical failure. |
| `profile-active-alternative-selects-operand` | Compose and the scanner both clear the profile selection. | Compose clears with the supplied literal. The scanner masks `PROFILE_TOKEN` under the token-name policy and returns Unknown for the selector. | Document the difference between the reference input and the evidence available to the scanner. |
| `file-valid-nested-selection-with-limited-coverage` | Compose clears the selection and the scanner returns Unknown. | Both reference builds and the current scanner clear the selected env file. | The frozen scanner expectation describes the earlier coverage limit. Keep the current legal outcome and record the historical mismatch. |

On the supported subset, the original suite observed seven true positives and five true negatives, with no Unknowns in that scored subset. The follow-up observed six true positives, three true negatives and one Unknown. Both had zero false positives and zero false negatives under the existing metric. The follow-up Unknown remains in its reported 10% Unknown rate.

To close the current release gate, preregister a new, family-separated evaluation with the same precision and recall thresholds, the same span requirements, and explicit inputs distinguishing complete, undisclosed and masked states. Review the new set as a prospective release criterion. Keep the previous failures and this adjudication linked alongside the new results. The repository owner can approve using that new evaluation for release acceptance once its evidence is available.
