# CW004 follow-up evaluation

This repository-authored evaluation follows the original frozen CW004 test. It uses new expression and host-state combinations in the same three structural fields, selected after the earlier result was known. It measures pinned reference conformance on these cases.

Commit the 14 cases, labels and this protocol before executing either command. Compose 2.40.3 from the pinned Ubuntu package runs in a clean environment. A reference rejection must identify the expected missing variable and include the fixed marker. A successful render is a clean reference outcome. Keep other failures, any disagreements and all results in the receipt.

The 10 supported cases use the existing precision and recall gates of 90% and 80%. Each ConfigWitness outcome must match its predeclared classification. Every observed reference defect must have a ConfigWitness source span covering the original scalar and a diagnostic naming the expected variable. The three undisclosed inputs must stay Unknown. The valid interpolated env-file selection is also expected to stay Unknown due to the scanner's existing incomplete coverage in that case.

Run from the repository root with `python benchmarks/scripts/compose_holdout.py --binary <release-executable> --wsl-distro Ubuntu-D --fixture benchmarks/fixtures/compose-cw004-followup.json --protocol benchmarks/fixtures/COMPOSE_CW004_FOLLOWUP.md --out <new-receipt.json>`.
