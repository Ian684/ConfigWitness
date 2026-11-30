First public preview of Confsequence, a local-first analyzer that traces configuration values across Docker Compose, dotenv, Dockerfile and Python/Pydantic, explains what Git changes do to effective values, finds cost-minimal counterexamples and proposes verified repairs. Everything runs offline without an API key.

This is a 0.1 preview, not a 1.0 release. The supported subset and its limits are listed in the README and the support matrix.

## Downloads

| File | Platform |
|---|---|
| `confsequence-0.1.0-windows-x64.zip` | Windows x64 |
| `confsequence-0.1.0-linux-x64.tar.gz` | Linux x64 |
| `confsequence-0.1.0-macos-arm64.tar.gz` | macOS Apple Silicon |
| `confsequence-0.1.0-macos-x64.tar.gz` | macOS Intel |
| `confsequence-0.1.0.vsix` | VS Code extension (install with *Install from VSIX*; set `confsequence.binaryPath`) |

Check the files against `SHA256SUMS`. Each archive contains the CLI, a synthetic example project, the schemas, the Python SDK, the documentation and third-party notices. On macOS, the unsigned binary may need `xattr -d com.apple.quarantine confsequence` before the first run.

## Quickstart

```console
./confsequence scan fixtures/workspace
./confsequence explain PORT --root fixtures/workspace --scope service:api
./confsequence studio --root fixtures/workspace
```

## What's included

- CLI: scan, explain, graph, semantic Git diff, counterexamples, repair preview and apply, coverage (including JUnit XML), and HTML, JSON, Markdown and SARIF reports.
- Studio, a local browser UI with ten views. It listens only on loopback.
- VS Code extension, a read-only MCP server and a Python SDK.
- Ten rule families (CW001–CW010). Each has a prospective evaluation set that was frozen before its first run.

Each archive was built natively on GitHub Actions. Before publishing, each one passed the bundled quickstart, the SDK example, a documentation link check and an authenticated Studio smoke test.
