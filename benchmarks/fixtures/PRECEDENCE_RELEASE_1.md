# CW003 prospective precedence evaluation, release set 1

Freeze the cases and evaluator in one commit before running either Compose or ConfigWitness. The method matches the [first CW003 set](PRECEDENCE_HOLDOUT.md) and reuses its test helpers: the pinned Compose build renders the selected `api` service `MODE`, ConfigWitness must report the same known value, a CW003 candidate for that key, and valid byte spans in exactly the files that hold lower-priority definitions. A case with no lower-priority definition must have no CW003 for the key.

The eight cases cover six families absent from the first set: `environment` and `env_file` declared in different Compose layers, a present or empty host value inside a default expression, the last of three files with a middle file that omits the key, a key repeated inside one file, a list entry whose value contains spaces and `=`, and an unrelated earlier key as a control.

Run the evaluator once per pinned reference and keep the first JUnit result, even if a later fix passes. A candidate override can be intentional, so these cases measure source conformance and are counted apart from proven defects.
