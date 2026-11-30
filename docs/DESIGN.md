# Design notes

Confsequence treats configuration the way a compiler treats a program. Several source languages (Compose, dotenv, Dockerfile, Python, Pydantic) are lowered into one typed intermediate representation. Analyses then run on that representation, and every result can be traced back to bytes in the original files.

## 1. A typed configuration IR

The core data model is the Configuration IR ([schema](../schemas/cir/v1.json)).

- **Keys are scoped.** `HOST_PORT` in host interpolation, `PORT` in a Compose service and `PORT` read by a Python process are three different keys. Two keys are linked only by an explicit edge that has evidence, never because their names match.
- **Values have five states:** Known, Missing, Null, Unknown and Conflict, plus Redacted for secrets. `Known("")` is not Missing, because Compose `${VAR:-x}` and `${VAR-x}` treat an empty value and an unset one differently.
- **Evidence has a kind.** Each definition is marked as observed in a file, derived by a modelled rule, assumed from the scenario, or Unknown. A Pydantic default never silently replaces an Unknown environment override.
- **Secrets are redacted when the model is built,** not at output time, so reports, SARIF, MCP and Studio cannot leak them by accident.

## 2. Version-pinned semantics, failing closed

Each adapter models one pinned release: Compose 2.40.3, Pydantic Settings 2.10.1, python-dotenv 1.1.1 and CPython 3.12.10. Behaviour is checked against the real implementation, not against documentation. Two examples:

- In Python `os.getenv("FLAG", "")` followed by `if flag:`, the string `"0"` is truthy, so the guarded required read still runs and can raise `KeyError`.
- Compose interpolates each file before merging. Values from `env_file` sit below `environment`, but an `environment` entry with no value forwards the host variable.

When a construct is outside the modelled subset, such as a dynamic key, a decorated function or a Compose `include`, the result is Unknown and the report says so. A dedicated evaluation checks that unsupported shapes are never reported as clear.

## 3. Resolution, provenance and impact

The resolver picks the effective definition for each key using precedence relations supplied by each adapter, not one global ordering. It keeps every overridden candidate along with the reason it lost. `explain` prints this chain. The dependency graph is a typed multigraph. Forward slices answer "what does this change affect?", and backward slices answer "where does this value come from?". An incremental resolver recomputes only the affected closure, and a test checks that it matches a full rebuild.

The semantic diff reads two Git commits as objects without checking them out. It compares effective values, not lines, so reordering a file or adding a comment produces no change. Changing a published host port such as `9000:8000` to `9001:8000` is reported as a host-mapping change, not as a change to the service's port.

## 4. Counterexample search

A rule is an invariant `P`, optionally guarded. The scenario gives assumptions `A` and a finite domain `D` for each variable. A counterexample is an assignment that satisfies `A ∧ D ∧ ¬P`.

- **Three-valued evaluation of partial assignments** prunes the search as soon as a rule is decided either way.
- **Cost-aware search** minimises `Σ wᵢ · changed(xᵢ)` relative to the current configuration, so the witness shows the fewest edits that cause a failure. A result is called optimal only after exhaustive search. Otherwise it is "best found" with the reason it stopped: node limit, timeout or an Unknown input.
- **Slicing** keeps only the variables that can affect the invariant, its guard or its assumptions. The witness is then extended back to the full model and checked again.
- **Verification is separate from search.** An independent evaluator re-checks every emitted assignment against assumptions, domain, guard and invariant. Results were also compared with brute-force enumeration and Z3.
- Before searching, the solver checks that `A ∧ D` is satisfiable, so contradictory assumptions cannot produce a "safe" answer.

## 5. Repairs that are checked before they are shown

Repair candidates are edits to files the user allows, such as changing one literal in a sample dotenv file. They are ranked by weighted cost, and each candidate records how many files and keys it changes. Each candidate is applied to a temporary copy and the whole workspace is re-analysed. The candidate is kept only if the target finding disappears and no protected rule is newly violated. If every candidate breaks a protected rule, the tool refuses and explains why. It never disables a feature or deletes a rule to make a check pass. Applying a repair requires the explicit candidate ID, re-checks the file's base hash, and writes a backup first.

## 6. Runtime confirmation

A model-level counterexample is a claim about the model. For the built-in fixture, `replay` runs the baseline, the witness and the repaired configuration in a locked-down Docker container. The container has no network and a read-only filesystem, runs as a non-root user with all capabilities dropped and limited memory and processes, and uses a fixed command list. A pre-written oracle then classifies each run as confirmed or not reproduced.

## 7. Evaluation method

Each evaluation set is committed before its first run, and its evaluator refuses to run if those files change. Labels come from the pinned reference implementation, never from Confsequence. When a first run fails, that receipt stays in the repository, and the fix is reported as a regression check rather than a blind result. The CW001 set 1 run (recall 0.5) and an evaluator bug in the CW005–CW007 set are both kept. See [evidence](EVIDENCE.md).

## 8. Engineering choices

- A Rust workspace with two crates: a pure analysis core and a CLI. All interfaces share the core's code paths: the Axum loopback API behind Studio (React, TypeScript, Vite), the VS Code extension, the MCP server and the SARIF output.
- The tool runs offline and has no telemetry. It never imports or executes the analysed code during a scan. Studio binds to loopback only and checks a per-session token and the Origin and Host headers.
- Four native release builds run on GitHub Actions, together with editor tests on all four platforms and deterministic parser mutation.

## What I would do next

- Measure the tool on real open-source projects with licensed, pinned commits.
- Add coverage-guided fuzzing.
- Support more Python call shapes and Compose `include` and `extends`.
- Run a usability study with real participants and screen readers.

## How it was built

The project was specified in a written development contract ([AGENTS.md](../AGENTS.md)) and implemented with AI coding agents working through that contract one task at a time. Every claim in the documentation is backed by a test or a stored receipt.
