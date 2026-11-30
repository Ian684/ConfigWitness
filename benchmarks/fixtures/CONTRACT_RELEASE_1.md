# CW005–CW007 prospective contract evaluation, release set 1

Freeze the cases and evaluator in one commit before running Compose or ConfigWitness. The three contracts and rule documents are unchanged from the [first multi-rule set](MULTI_RULE_HOLDOUT.md): cache namespace equality (CW005), a live queue requiring a supported payload format or a compatibility bridge (CW006), and matching encoding and framing (CW007). The evaluator imports them from `multi_rule_holdout.py`.

That set used literal environment maps only. This set moves the same values through six other routes: a service env file, declared host inputs, a default for a declared-missing host input, `environment` overriding an env file, a second Compose file overriding the first, and list-form environment entries. One case uses an undeclared host input and is outside the supported subset. Its label records the reference's empty substitution, and the scanner must keep the result Unknown.

The pinned Compose build renders each case with only the declared host values. The contract is evaluated on the rendered `api` and `worker` environments without querying ConfigWitness. A supported defect needs a proven finding whose source spans cover every frozen `[path, line]` evidence location. A supported legal case needs no finding for its rule. Precision and recall thresholds stay at 0.90 and 0.80. The name-only and regex baselines from the first set are reported alongside, per contract and per mechanism. Keep the first receipt.

## Evaluator correction after the first run

The first receipt (`contract-release-1-f750d11-native-first-20261130.json`) is kept. Its evaluator wrote host bindings under the owner `holdout`, but the environment metadata contract requires the scenario id. The scanner rejected that metadata and kept all four declared-host cases Unknown. The correction sets the owner to `contract-release` and leaves the cases, labels and scoring unchanged. The freeze check now covers the case manifest and shared contract module; the evaluator change is recorded in Git.
