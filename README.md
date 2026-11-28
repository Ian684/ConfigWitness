# ConfigWitness

Trace where a configuration value came from, compare what a Git change actually does, and test the consequences offline.

![ConfigWitness demo drawn from CLI output and a recorded Docker replay](docs/demo.gif)

Build from source with Rust 1.100.0 and the locked dependencies available locally.

```console
cargo build --release --locked --offline -p configwitness
cargo run --locked --offline -p configwitness -- demo
cargo run --locked --offline -p configwitness -- scan fixtures/workspace
```

Explore the same fixture with `explain PORT --root fixtures/workspace --scope service:api`, or run `counterexamples` to see a verified witness from a finite domain. For a committed repository, `diff BASE HEAD` reads Git objects without changing the working tree.

`studio` opens a loopback workflow for configuration sources, graph evidence, findings, and report export. Static analysis and Studio run locally without an API key. `replay` is an explicit opt-in for the supported synthetic witness.

See the [support matrix](docs/semantics/SUPPORT.md), [繁體中文快速入門](docs/quickstart-zh-TW.md), and [development status](STATUS.md). The current local artifacts are development builds.
