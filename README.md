# Confsequence

Trace where a configuration value came from, compare what a Git change actually does, and test the consequences offline.

![Confsequence shows an optimal counterexample, its matching Git regression, the source chain, and a Docker-verified repair](docs/demo.gif)

The 24-second demo shows selected output from one synthetic run. It was recorded before the rename and shows the earlier `configwitness` command. Docker reproduces the failure and verifies the repaired configuration with the fallback setting preserved. [Terminal recording](docs/demo.cast) · [Verification receipt](benchmarks/raw/repair-demo-recording-windows-wsl-20261128.json)

From the extracted development archive, run the included synthetic project without installing dependencies.

```console
./confsequence demo
./confsequence scan fixtures/workspace
```

On Windows PowerShell, use `.\confsequence.exe` in place of `./confsequence`.

The archive includes the versioned schemas, Studio OpenAPI document, and a standard-library-only Python SDK. Run its example with the absolute path to the extracted executable.

```console
python3 sdk/python/example.py "$PWD/confsequence" fixtures/workspace
```

For PowerShell, pass `(Resolve-Path .\confsequence.exe)` as the executable argument.

Build from source with Rust 1.100.0 and the locked dependencies available locally.

```console
cargo build --release --locked --offline -p confsequence
cargo run --locked --offline -p confsequence -- demo
cargo run --locked --offline -p confsequence -- scan fixtures/workspace
```

Explore the same fixture with `explain PORT --root fixtures/workspace --scope service:api`, or run `counterexamples` to see a verified witness from a finite domain. For a committed repository, `diff BASE HEAD` reads Git objects without changing the working tree.

In the published-port control, the Git change from `9000:8000` to `9001:8000` changes only the host mapping. The semantic diff shows the host’s published-port entries changing while the container target and service settings remain stable. [Semantic diff receipt](benchmarks/raw/semantic-diff-linux-20261128.json)

`studio` opens a loopback workflow for configuration sources, graph evidence, findings, and report export. Static analysis and Studio run locally without an API key. `replay` is an explicit opt-in for the supported synthetic witness.

In Benchmark & Replay, load the built-in experiment receipts to inspect timings, reference runs and incomplete evaluations. Each receipt can be downloaded as the original JSON.

After analyzing the Demo project, use Reports & Settings to download a PNG with the synthetic scan counts and source-backed findings.

The [GitHub Actions SARIF example](.github/workflows/sarif-example.yml) builds the CLI and produces a redacted report artifact with repository-relative source paths. Run it manually with `upload_code_scanning` to opt in to Code Scanning on the default branch.

To reuse a Studio draft in the CLI, download it from Scenario & Coverage and run `confsequence scenario --draft scenario-draft.json > scenario.json`. Pass `--base` with the scenario file used to launch Studio if you selected one. Use the result with `scan --scenario scenario.json` from the same workspace.

See the [support matrix](docs/semantics/SUPPORT.md), [繁體中文快速入門](docs/quickstart-zh-TW.md), and [development status](STATUS.md). The current local artifacts are development builds.

Confsequence is distributed under the [MIT License](LICENSE). CLI archives also include notices for the bundled dependencies.
