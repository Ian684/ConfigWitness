
# Contributing

Read [AGENTS.md](AGENTS.md) and check the [task ledger](TASKS.md) before changing an adapter or output contract. Add a small synthetic fixture when the change addresses a specific semantic gap.

Run `python scripts/check.py` with the pinned Rust and Python dependencies. Use the corresponding reference test for dotenv, Compose, Python, or Pydantic changes and record the version and exact outcome. A claim of runtime behavior needs an independent observation.

Keep reports and issue attachments free of credentials and private configuration. Use a synthetic repository and report security issues as described in [SECURITY.md](SECURITY.md).
