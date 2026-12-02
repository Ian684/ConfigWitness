# Real-project evaluation (2026-11-30)

Every earlier evaluation used synthetic projects written for Confsequence. This one runs the scanner on 15 public, widely used projects that ship Docker Compose and `.env` files. It records what the scanner could read and what it reported, and checks every finding by hand.

## Corpus and method

- **Projects.** The 15 projects are listed in [corpus.json](../benchmarks/real-projects/corpus.json), each with its pinned commit and the folders read:
  - appwrite, authentik, dify, docker-zulip, the FastAPI full-stack template, immich, mastodon, mattermost-docker, netbox-docker, outline, paperless-ngx, penpot, plausible community edition, sentry self-hosted and supabase.
  - Projects were chosen for having Compose and env files, before the scanner ran on any of them.
- **How they were read.**
  - Each repository was cloned shallowly. For large repositories, only the Docker folder was taken.
  - Their code was never executed. `confsequence scan . --format json` only reads files.
- **Reproducing.** `python benchmarks/real-projects/run.py BINARY WORK_DIR` re-fetches the pinned commits and rescans them. The summary numbers are in [results-2026-11-30.json](../benchmarks/real-projects/results-2026-11-30.json).
- **Triage.** Every finding was checked against the project's files by one reviewer, the developer's AI assistant. A finding counts as correct only when the files support it.

## First run (v0.1.0, unchanged)

| | Total over 15 projects |
|---|---|
| Configuration values modelled | 234 |
| Dependencies modelled | 132 |
| Findings | 84, all at note level |
| Real configuration defects among them | **0** |
| Correct "inconclusive" results | 5: immich and plausible ship no `.env`, so required inputs are genuinely unknown |
| False positives | **75** |
| Not defects (notes) | 4: a Python `os.getenv` default reported as an overridden setting |

The 75 false positives had two causes:
- **74 CW009 "potentially unused setting".**
  - 72 in supabase and 1 in dify: the variables are used, but by Compose files that could not be modelled.
  - 1 in dify: `COMPOSE_PROFILES` is read by Compose itself.
- **1 CW004 in the FastAPI template:** the value is in `.env`, but the scanner does not read it there.

**Coverage was the deeper problem.** In 6 of 15 projects, the main Compose file was rejected as a whole because of one construct outside the modelled subset:
- **YAML anchors and merge keys** (`x-env: &env`, `<<: *env`) in sentry, dify, netbox, appwrite and penpot;
- **a plain decimal** `IMGPROXY_MAX_SRC_RESOLUTION: 16.8` in one supabase service;
- **dotted container variable names** such as `cluster.name` in dify's Elasticsearch service.

The synthetic sets never contained any of these.

## Changes (ADR-040)

- **Anchors, aliases and merge keys are expanded** as pinned Compose 2.40.3 applies them, checked with `docker compose config`:
  - keys written in the mapping win over merged ones;
  - an earlier merged mapping wins over a later one;
  - alias expansion is bounded, so a "billion laughs" input stops with a limit error.
- **A plain boolean or non-integer number in `environment` is Unknown for that binding only.** Compose formats `1e3` as `1000` and `0.10` as `0.1`, which is not modelled.
- **Container names follow Compose:** `cluster.name`, `my-key` and `a/b` are accepted.
- **CW009 abstains when a Compose file in the workspace could not be read or modelled,** and never reports variables that Compose reads itself (`COMPOSE_*`, `DOCKER_HOST`, …).

## Second run (after the changes)

| | Before | After |
|---|---|---|
| Configuration values modelled | 234 | **684** |
| Dependencies modelled | 132 | **498** |
| Findings | 84 | **10** |
| False positives | 75 | **0** |
| New findings | – | 0 |

The 10 remaining findings are the 5 correct "inconclusive" results, the 4 notes, and the FastAPI CW004.

**Coverage changes.**
- supabase went from 0 to 290 dependencies, penpot from 0 to 51, and dify from 0 to 25.
- **Still not modelled:**
  - appwrite: `extends` is unsupported.
  - sentry: one health check uses a flow sequence with an inner comment and a trailing comma, which the YAML parser library rejects. This makes the whole file fail.
  - zulip and outline: env files that are not available.
  - supabase: the overlay files.

## What this shows

- **On real projects, Confsequence did not find a configuration defect.** These are maintained, popular projects that run in production, and the scanner's strongest rules (counterexamples, repairs) need rules and domains the projects do not declare.
- **The evaluation found real weaknesses that synthetic sets had missed:**
  - a coverage gap that silently turned 6 main Compose files into Unknown;
  - one rule that reported "unused" when it should have abstained.

  All were fixed with tests and checked against pinned Compose.
- **Limits.**
  - 15 projects and one reviewer.
  - The second run uses the same corpus that motivated the changes, so it is not held out. A new corpus would be needed to measure the fixed scanner fairly.
