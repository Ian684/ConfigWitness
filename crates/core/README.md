# confsequence-core

The analysis library behind [Confsequence](https://github.com/Ian684/Confsequence):
- a typed configuration IR with scopes, provenance and explicit Unknown;
- version-pinned readers for Docker Compose 2.40.3, dotenv, Dockerfile and Python/Pydantic Settings;
- precedence and dependency resolution, rules CW001–CW010 and a semantic Git diff;
- finite-domain counterexample search and verified repairs.

Most users want the `confsequence` command-line tool (`cargo install confsequence`). This crate's API is not yet stable.

License: MIT.
