# confsequence

**Don't just diff configurations. Understand their consequences.**

Confsequence is a local-first configuration analyzer for Docker Compose, dotenv, Dockerfile and Python/Pydantic projects. It traces where each setting really comes from, explains what a Git change does to effective values, finds the smallest combination of settings that breaks a rule, and proposes a fix that it verifies before showing it. Everything runs offline, with no AI model or API key.

```sh
cargo install confsequence
confsequence scan path/to/project
confsequence explain PORT --root path/to/project
confsequence studio --root path/to/project
```

The Compose subset follows pinned Compose 2.40.3. Anything outside the modelled subset is reported as Unknown instead of being guessed.

The demo, the design notes, the evidence and the real-project evaluation are in the repository: https://github.com/Ian684/Confsequence

License: MIT.
