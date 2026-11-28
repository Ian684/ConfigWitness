# Related work

Desk review started 2026-11-28. Scope includes tools and author-published research for policy checks, cross-layer configuration, feature interactions, symbolic constraints and repair. Capabilities in this table are documented observations. A question mark records a capability outside the available evidence. The initial review provides no novelty, speed or legal-clearance claim.

| System | Version/license evidence | Cross-scope / provenance | Semantic diff | Witness / repair | Runtime / offline |
|---|---|---|---|---|---|
| dotenv-linter | Upstream repository documents MIT | dotenv checks and local diagnostics | ? | Lint fixes / policy counterexample unknown | CLI; runtime and offline smoke pending |
| Docker Compose config | v2.40.3 reference target; upstream Apache-2.0 | Merge and resolve Compose model; application lineage unknown | Renders normalized model / diff unknown | Input validation; witness and repair unknown | Config renders; offline smoke pending |
| Conftest / OPA | Upstream Conftest Apache-2.0 | Rego policy over structured input; automatic app/host lineage unknown | ? | Policy violations; minimal assignment and patch unknown | Local CLI; offline smoke pending |
| openctest / ctests | OSDI 2020 publisher abstract; prototype version/license not confirmed here | Connects configuration to affected code tests | Tests configuration changes in context / IR diff unknown | Test failures as evidence; minimum symbolic repair unknown | Reuses software tests; reproduction pending |
| Range fixes | Author PDF and university author copy, ICSE 2012; code/license unverified | Constraint interactions in configuration models | ? | Derives repair ranges for violated constraints | Reproduction pending |
| Feature model diagnosis | University repository and journal record | Constraints over feature choices | ? | Diagnoses and repairs invalid selections with CSP | Reproduction pending |

- [dotenv-linter upstream](https://github.com/dotenv-linter/dotenv-linter)
- [Compose v2.40.3 release](https://github.com/docker/compose/releases/tag/v2.40.3) · [Compose config](https://docs.docker.com/reference/cli/docker/compose/config/)
- [Conftest docs](https://www.conftest.dev/) · [Conftest upstream](https://github.com/open-policy-agent/conftest)
- [OSDI publisher record](https://www.usenix.org/conference/osdi20/presentation/sun) · [openctest repository](https://github.com/xlab-uiuc/openctest)
- [Range fixes, author paper](https://xiongyingfei.github.io/papers/ICSE12.pdf) · [University copy](https://gsd.uwaterloo.ca/sites/default/files/ICSE12%20-%20final.pdf)
- [Feature model diagnosis, University of Seville](https://idus.us.es/items/636582b4-0806-4101-9df1-c6899db1a9f7)

The experiment to run here compares scope- and guard-aware slices against full model solving and key-only slices, with independent replay and verification in the full model. Related prior art already includes test-linked configurations, feature conflicts and constraint-guided repairs. Patent and product-name clearance remain release tasks.

## Operational comparison and patent desk search

The official Kubernetes reference describes a difference between a live resource and its would-be applied version. The Terraform reference describes a proposed infrastructure plan based on current configuration and prior state. These are useful controls for how an operator reads changes. The ConfigWitness demonstration starts with two local commits and follows declared configuration links to a finite-domain witness and a local fixture. [Kubernetes](https://kubernetes.io/docs/reference/kubectl/generated/kubectl_diff/) · [Terraform](https://developer.hashicorp.com/terraform/cli/commands/plan)

A public patent text describes constraint rules for an interactive product configurator. That is prior art for representing valid combinations and does not resolve whether a specific source-to-runtime workflow is novel. The search used terms including “configuration validity rules”, “configuration repair”, “settings dependency”, and “application damage detection”. It was an initial desk search and did not establish patent clearance. [Published patent US5844554A](https://patents.google.com/patent/US5844554A/en)

The local experiment compared the CIR with name-only and cross-file regex controls on one required-setting rule, plus a wider bounded solver oracle. The test fixtures were authored for the project. Broader, independent holdout evidence is needed before making a quality or novelty claim. [Experiment ledger](../../benchmarks/README.md)

## Package name lookup

On 2026-11-29 the exact package name `configwitness` returned HTTP 404 on crates.io, npm and PyPI. The exact extension identifier `configwitness-dev.configwitness` returned HTTP 404 on the Visual Studio Marketplace and Open VSX. These are point-in-time responses for the listed names and publishers. Registry reservation rules, similar names and trademark databases remain outside this check. [crates.io](https://crates.io/api/v1/crates/configwitness) · [npm](https://registry.npmjs.org/configwitness) · [PyPI](https://pypi.org/pypi/configwitness/json) · [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=configwitness-dev.configwitness) · [Open VSX](https://open-vsx.org/api/configwitness-dev/configwitness)
