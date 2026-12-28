# Contributing to diffrisk

Thanks for contributing. `diffrisk` aims to stay small, deterministic, zero-LLM, and readable in ~15 minutes. Read [`AGENTS.md`](AGENTS.md) for the repo's design principles before opening a large PR.

## Local Development

Requirements: Rust stable (edition 2024).

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Quick smoke run:

```bash
cargo run -- --file tests/fixtures/sample.diff --explain
cargo run -- rules --format json
```

## Architecture (Current v0.1)

| File | Responsibility |
| --- | --- |
| `src/diff.rs` | Unified git diff parser (`FileDiff`, `Hunk`, `DiffLine`) |
| `src/classify.rs` | Single-source `RULES` catalog (22 built-in rules), risk tiers, chapters, scoring |
| `src/config.rs` | `.diffrisk.toml` loader and validation (`ignore`, `disable`, `[weights]`, `[[rules]]`) |
| `src/metrics.rs` | Blast radius, assertion-to-code ratio delta, post-approval drift |
| `src/render.rs` | `text`, `json`, and `md` renderers |
| `src/main.rs` | `clap` CLI, stdin/pager mode, exit codes |
| `tests/fixtures/` | Real-world sample `.diff` fixtures |

## 1-File-Per-Rule / Adapter Guide

Keep contributions small and self-contained — one rule, fixture, language detector, or adapter per PR:

- **Built-in risk rule (today):** Add one `RuleInfo` entry to `RULES` in `src/classify.rs` (with a clear `<kind>/<name>` ID like `path/ci` or `line/sql-destructive`), wire its matcher, and add unit tests covering both a true positive and a false positive.
- **Custom/framework rule pack (v0.2):** Add one standalone TOML pack file (e.g. `packs/nextjs.toml` or `packs/terraform.toml`) that loads cleanly via `diffrisk --config`.
- **Language assertion detector (v0.2):** Keep each language's matcher isolated in its own helper (one file per language if it grows beyond a few lines) with positive and negative diff snippets.
- **Forge adapter (v0.2):** Keep each forge integration (GitLab, Gitea, Forgejo) in its own file without adding network calls or API keys to core scoring.

Every rule and matcher must be **deterministic**: identical diff input must always produce identical findings and scores.

## Commit Messages & PR Titles

Use [Conventional Commits](https://www.conventionalcommits.org/) (`<type>: <short imperative summary>`):

- `feat:` — new user-facing capability or rule
- `fix:` — bug fix or false-positive fix
- `docs:` — README, roadmap, comments, or guides
- `test:` — tests or fixtures only
- `refactor:` — internal cleanup with no behavior change
- `ci:` / `chore:` — workflows, release, or tooling

Keep the first line concise and lowercase (e.g. `feat: add IAM wildcard risk rule`). PR titles should follow the same format since PRs are squash-merged or read directly in the changelog.

## PR Checklist

- [ ] Focused scope (one rule, fix, fixture, or adapter per PR).
- [ ] No LLM calls, API keys, or network dependencies added to core scoring.
- [ ] New dependencies justified (keep `Cargo.toml` lean).
- [ ] Unit/integration tests added, including false-positive cases for rule changes.
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` pass.
- [ ] Docs updated if CLI flags or `.diffrisk.toml` fields changed.

## Good First Issues

1. **Add a language assertion detector** (`src/metrics.rs`): support Java (`assertEquals`, `assertThat`), Ruby (`expect(...).to`), PHP (`$this->assert`), or C# (`Assert.`) with unit tests.
2. **Add real-world OSS PR fixtures** (`tests/fixtures/`): save anonymized real `.diff` snapshots (dependency bump, refactor, hotfix, migration) and verify expected risk tiers and false positives.
3. **Author a framework `.diffrisk.toml` rule pack**: create a starter config for Next.js, Rails, Django, Terraform, K8s, or Prisma/Drizzle tested with `diffrisk --config`.
4. **Add one high-signal deterministic rule** (`src/classify.rs`): e.g. permissive IAM wildcard (`"Action": "*"` / `"Resource": "*"`), disabled CSRF middleware, or Dockerfile `curl | sh` without checksum, with true- and false-positive tests.
5. **Tighten existing rule precision**: add negative tests for comments/docs/test fixtures that currently trigger false positives on line rules (e.g. `line/sql-destructive` or `line/cors-wildcard`) and refine matching without regex bloat.
