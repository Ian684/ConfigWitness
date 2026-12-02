Confsequence 0.1.3 is the first release with an evaluation on real projects, an online demo and a crates.io package. It is still a 0.1 preview, not a 1.0 release.

## What's new since 0.1.0

- **Real-project evaluation.**
  - Confsequence was run on 15 public projects that ship Compose and env files: sentry self-hosted, supabase, dify, immich, mastodon, appwrite and others. Every finding was checked by hand ([report](https://github.com/Ian684/Confsequence/blob/main/docs/REAL_PROJECTS.md)).
  - The first run found no defect and 75 false positives, and the main Compose file of 6 projects was not modelled.
  - After the fixes below: 0 false positives, and modelled dependencies rose from 132 to 498. The second run uses the same corpus, so it is not held out.
- **Compose:**
  - YAML anchors, aliases and merge keys are expanded as pinned Compose 2.40.3 applies them, with bounded expansion.
  - A plain boolean or non-integer number makes only its binding Unknown, not the whole file.
  - Container names with dots and dashes are accepted.
- **CW009** abstains when a Compose file could not be modelled, and skips variables Compose reads itself.
- **`cargo install confsequence`** installs from crates.io.
- **[Online demo](https://ian684.github.io/Confsequence/)**: the Studio on the bundled synthetic project, read-only.

The v0.1.1 and v0.1.2 tags have no releases: their builds failed a documentation link check and a missing release-notes file. 0.1.3 has the same analysis code as crates.io 0.1.1 and 0.1.2.

## Downloads

| File | Platform |
|---|---|
| `confsequence-0.1.3-windows-x64.zip` | Windows x64 |
| `confsequence-0.1.3-linux-x64.tar.gz` | Linux x64 |
| `confsequence-0.1.3-macos-arm64.tar.gz` | macOS Apple Silicon |
| `confsequence-0.1.3-macos-x64.tar.gz` | macOS Intel |
| `confsequence-0.1.3.vsix` | VS Code extension (install with *Install from VSIX*; set `confsequence.binaryPath`) |

Check the files against `SHA256SUMS`. On macOS, the unsigned binary may need `xattr -d com.apple.quarantine confsequence` before the first run.
