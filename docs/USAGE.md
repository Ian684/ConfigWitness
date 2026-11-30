# Usage

## Run the bundled project

From the extracted release archive, run the included synthetic project without installing dependencies. On Windows PowerShell use `.\confsequence.exe` in place of `./confsequence`.

```console
./confsequence demo
./confsequence scan fixtures/workspace
./confsequence explain PORT --root fixtures/workspace --scope service:api
./confsequence graph --workspace fixtures/workspace --root HOST_PORT --format dot
./confsequence counterexamples
```

`explain` lists the definition chosen for `service:api PORT`, the definitions it overrode, and the upstream `HOST_PORT` binding. `counterexamples` prints a verified witness from a finite domain, with the full assignment and the changes from the baseline.

## Compare commits and preview a repair

In a Git repository, `confsequence diff HEAD~1 HEAD` compares the two committed revisions. It reads Git objects directly and leaves the working tree and index untouched. Changes that involve a redacted value can be reported as inconclusive.

In the published-port control, changing `9000:8000` to `9001:8000` changes only the host mapping. The semantic diff shows the host's published-port entries changing while the container target and service settings stay the same.

```console
./confsequence repair --root fixtures/workspace --rules fixtures/workspace/repair.rules.json --domain fixtures/workspace/repair.domain.json --finding published-port --allow .env.example
```

The preview re-analyses each candidate edit and checks the worker's protected rule. `--apply` accepts only a plain sample dotenv file that can be backed up safely, and it requires the explicit candidate ID from the preview.

## Studio, reports and CI

```console
./confsequence studio --root fixtures/workspace
./confsequence report --root fixtures/workspace --format html --out report.html
./confsequence scan fixtures/workspace --format sarif
```

Studio listens only on loopback; open the session URL the CLI prints. In Benchmark & Replay you can load the built-in experiment receipts. After analyzing the Demo project, Reports & Settings can export JSON, HTML or SARIF and a PNG summary. The replay of the synthetic witness needs an explicit launch flag and a verified isolation runtime.

To reuse a Studio draft in the CLI, download it from Scenario & Coverage and run `confsequence scenario --draft scenario-draft.json > scenario.json`. Pass `--base` with the scenario file used to launch Studio if you chose one.

Test coverage can come from a JUnit XML report: `confsequence coverage --observations plan.json --junit report.xml`.

The GitHub Actions SARIF example in `.github/workflows/sarif-example.yml` builds the CLI and uploads a redacted report artifact. Run it manually with `upload_code_scanning` to send results to Code Scanning.

## SDK

The archive includes the versioned schemas, the Studio OpenAPI document and a standard-library-only Python SDK. Run the example with the absolute path to the extracted executable.

```console
python3 sdk/python/example.py "$PWD/confsequence" fixtures/workspace
```

In PowerShell, pass `(Resolve-Path .\confsequence.exe)` as the executable.

## Build from source

Use Rust 1.100.0 with the locked dependencies.

```console
cargo build --release --locked -p confsequence
cargo run --locked -p confsequence -- scan fixtures/workspace
```

See the [support matrix](semantics/SUPPORT.md) for the exact modelled subset of each format.
