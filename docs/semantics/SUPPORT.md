# Reference semantics and oracle plan

This is the P0 target matrix. Release support requires P2 conformance receipts.

| Surface | Reference | Planned supported subset | Independent check |
|---|---|---|---|
| Python | CPython 3.12.10 on Linux and Windows | Literal keys, direct os aliases, getenv, environ get/subscript, literal defaults, explicit casts, simple guards and local bindings | Run trusted synthetic Python fixtures with a fixed environment; record value, exception or branch |
| Pydantic Settings | settings 2.10.1 / Pydantic 2.11.7 | BaseSettings, SettingsConfigDict, aliases, prefix, case mode, nested delimiter, supported scalar and Field constraints | Instantiate trusted fixture models in a separate pinned virtual environment; compare missing/accepted/rejected and provenance expectations |
| dotenv | Compose v2.40.3 and python-dotenv 1.1.1 separately | Quoting, comments, absent/empty, duplicate assignment, escapes, CRLF, Unicode and supported expansion | Use official reader per dialect with clean env and compare observations, including named dialect differences |
| Compose | v2.40.3; Ubuntu reference build pinned separately | Environment map/list, ordered env files, host defaults and required interpolation, literal dollar, per-file interpolation before merge, static profiles and port scopes | Version-gated docker compose config --format json using synthetic fixtures and fixed cwd; inspect runtime precedence cases only using approved isolated fixtures |
| Dockerfile | Dockerfile syntax 1.x static ENV subset | Explicit stage, known ARG, literal ENV; unknown base metadata or unsupported expansion is Unknown | Hand label source spans and independently compare trusted fixture image config where permitted |
| JSON / YAML / TOML | RFC 8259 / YAML 1.2 / TOML 1.0 | Structural spans only, bounded nesting, explicit rejection/unknown for unsupported tags, anchors and ambiguous keys | Grammar fixtures with hand-labelled spans and malformed inputs |
| Git | Git 2.56.0 on development host | Read revision objects, separate working tree mode; handle renames, binary and submodules explicitly | Generate throwaway commits and check both report and unchanged working tree |

Compose host input and service runtime bindings are separate namespaces. The default operators with and without a colon differ on empty values. Host port bindings and internal container ports retain distinct roles. [Compose interpolation](https://docs.docker.com/reference/compose-file/interpolation/) · [Compose precedence](https://docs.docker.com/compose/how-tos/environment-variables/envvars-precedence/)

When an interpolation operator supplies a default or alternative, its host input remains a guard dependency in the graph. With explicit host metadata, CW004 keeps undisclosed direct inputs inconclusive. Without a sample dotenv file or selected metadata, the default Compose model uses an empty host environment. Nested references are recorded for the branch evaluated in the selected scenario. Failed required interpolation reports the first rejected scalar's location before the Compose project model is built.

Compose v2.40.3 pins compose-go v2.9.1. Its default, alternative and required operators expand the operand before looking up the outer variable. In the frozen profile case, the pinned Ubuntu build rejected a missing required variable inside the default even though the outer variable was set. ConfigWitness evaluated the selected branch and produced no finding. This remains a version-specific conformance gap and an incomplete CW004 holdout. [Compose dependency pin](https://github.com/docker/compose/blob/v2.40.3/go.mod#L9) · [compose-go evaluation order](https://github.com/compose-spec/compose-go/blob/v2.9.1/template/template.go#L281-L335) · [Rerun receipt](../../benchmarks/raw/compose-cw004-holdout-windows-20261128-ide-recheck.json)

Required interpolations in service environment settings can affect project validation before merging or profile filtering. The dependency graph records this validation for overridden or inactive settings, so CW009 only flags sample settings with no observed consumer.

Pydantic settings source priority includes init, environment, dotenv, secrets and defaults. Custom source ordering, validators and dynamic Python remain Unknown where their effects cannot be established. [Pinned upstream source](https://github.com/pydantic/pydantic-settings/tree/v2.10.1)

Explicit process metadata can override a supported Pydantic `str` default. The model supports exact matching in case-sensitive POSIX scenarios and ASCII case folding in case-insensitive scenarios. Static aliases are evaluated in declaration order, and `env_ignore_empty` controls whether an empty string selects the alias. The selected definition points to the original metadata span. The default remains a candidate. Omitted, redacted and case-fold-colliding aliases retain uncertainty. Initializer values, dotenv and secrets source priority, non-ASCII case folding and coercion outside plain strings remain outside this override slice.

For E01 keep explicit `expected`, `unknown`, `mismatch` and `oracle_unavailable` outcomes. Refuse mismatched oracle versions. Run a fixed synthetic fixture before consuming inputs, capture versions in every result, and keep the fixture oracle independent of CIR. Pin holdout families before evaluation: nested setting alias with delimiter, per-file merge and port scope, dynamic read with conditional fallback, and trust-boundary rejection. Variants of the same family stay in one split. Add adversarial cases independently of quality metrics.

## Implemented slices

The Python-dotenv slice models an explicitly empty external environment, ordered definitions, duplicate keys, multiline quoted values, references and source coordinates. Nested expansion outside the tested grammar remains Unknown. The scanner assumes the selected sample or a declared input and never imports a process environment implicitly.

The Dockerfile slice models plain FROM, stage-local ARG, continued ENV instructions and supported static expansion. It retains uncertainty for external images and rejects unsupported forms, including heredocs. An isolated scratch fixture verified selected image ENV and CLI override semantics on Docker Engine 29.1.3. [Dockerfile reference](https://docs.docker.com/reference/dockerfile/#env)

The Compose reader handles `environment`, short and long `ports`, project-wide profile activation and ordered document layering. It resolves explicitly supplied standard and raw `env_file` contents and retains overridden source locations. Host published and container target ports use distinct keys. Top-level includes, extends, aliases, tags and implicit activation from explicit service targets remain outside the supported subset.

The Python AST reader identifies direct module and function-local imports, literal defaults, direct casts, basic truthiness guards, and unknown dynamic keys. An explicitly declared process mapping connects container environment to supported module reads. The Pydantic reader records typed fields, alias choices, prefix, case mode, empty-input policy, nested delimiters and integer bounds. Custom source ordering, function-global imports, custom validators, and unsupported casts retain uncertainty.

For bare `int()` casts of known strings, the scanner accepts surrounding whitespace, a sign and ASCII decimal digits with an optional single underscore between digits. Values outside the signed 64-bit range, non-ASCII decimal digits and invalid integer strings remain Unknown. The conformance tests compare the scanner with CPython 3.12.10 and keep the original source line.

Use [environment metadata](../../schemas/environment/v1.json) for explicit host, process and image inputs. The [workspace fixture](../../fixtures/workspace/scenario-testing.json) traces one value across host interpolation, service settings, container runtime, process environment and a Python read. No adapter assumes that equal names in different scopes identify the same setting.
