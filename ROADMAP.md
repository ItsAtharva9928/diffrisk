# diffrisk Roadmap

Deterministic, zero-LLM, MIT-licensed single-binary Rust CLI for PR risk gating and chaptered git diff review.

## v0.1 — 14-Day Core (Shippable Single Binary)

- [x] **Day 0 — Workspace & learning rules** (`f204700`, `7ca9ca2`)
  - Orca Git workspace + public GitHub repo (`ItsAtharva9928/diffrisk`).
  - `AGENTS.md` locking in the teach-as-you-build workflow.
- [x] **Step 1 — Toolchain, crate & license** (`df4dc12`)
  - Rust `1.101.0` (`rustup`), `Cargo.toml` (edition 2024, MIT, zero deps), `LICENSE`.
- [x] **Step 2 — Unified diff parser (`src/diff.rs`)** (`df4dc12`)
  - Parses `git diff` headers, hunks, `Added`/`Removed`/`Context` lines, renames, `\ No newline`.
  - Sample fixture (`tests/fixtures/sample.diff`) + 3 unit tests.
- [x] **Step 3 — Deterministic risk classifier (`src/classify.rs`)** (`0a80bd3`, `9471b22`)
  - Single-source `RULES` catalog with **22 built-in rules** (7 path, 3 status, 12 line).
  - Risk tiers (`LOW`/`MED`/`HIGH`), 9 review chapters, sorted highest-risk first, 7 unit tests.
  - Preview subcommand: `diffrisk rules`.
- [x] **Step 3.5 (optional) — Custom config (`.diffrisk.toml`)** (`src/config.rs`)
  - Disable noisy rules, override point weights, add custom path/line rules & ignored patterns.
  - Uses `serde` + `toml` with `deny_unknown_fields` typo protection; 2 config tests + 1 classifier integration test.
- [x] **Step 4 — Metrics & drift (`src/metrics.rs`)**
  - Blast radius (file mix, additions/deletions, churn, budget helper).
  - Assertion-to-code ratio delta (added prod lines vs added/removed test assertions for TS/JS/Py/Go/Rust).
  - Post-approval drift helper filtering `<approved-sha>..HEAD` to MED/HIGH files; 4 unit tests.
- [x] **Step 5 — Output renderers (`src/render.rs`)** (`8aba240`)
  - Chaptered terminal output (HIGH/MED/LOW, collapsible LOW/generated summary, pager-safe).
  - `--format json` (CI labelers / policies) and `--format md` (PR sticky comment).
  - `--explain` toggle showing exact `rule_id` and point breakdown.
- [x] **Step 6 — Real CLI & Git integration (`src/main.rs`)** (`8aba240`)
  - `clap` subcommands: `diffrisk [rev-range]`, `diffrisk rules`, `diffrisk drift <sha>..HEAD`.
  - Stdin / `core.pager` mode (`git -c core.pager=diffrisk diff`).
  - Budget gates: `--max-risk <low|med|high>`, `--max-files <n>`, exit code `1` on fail.
- [x] **Step 7 — CI, Action & launch docs** (`8aba240`)
  - GitHub Actions CI (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`), cross-platform release workflow, composite GH Action (`action.yml`).
  - Crisp `README.md` (install, CLI contract, `.diffrisk.toml`, comparison table, non-goals).
  - `CONTRIBUTING.md` with 1-file-per-rule/adapter guide + 5 `good first issue` ideas.
  - Remaining follow-up: continue calibrating false positives against 10–20 real OSS PR diffs saved as fixtures.
- [x] **Release `v0.1.0`** (`1668d16`, tag `v0.1.0`)

## v0.1 Stretch (Cut if Schedule Slips)

- [ ] `tree-sitter` touched-symbol summary (`fn` / `struct` / `class` headers per file).
- [ ] `diffrisk export-lessons --pr <n> --out REVIEW_RULES.md` (via `gh` CLI JSON).

## v0.2 — Contributor Surface & Ecosystem

- Framework/stack risk-rule YAML/TOML packs (Next.js, Rails, Django, Terraform, K8s, Prisma/Drizzle).
- Language assertion-detector packs (Java, Ruby, PHP, C#, Elixir).
- Forge adapters (GitLab, Gitea, Forgejo) for PR labeling & `export-lessons`.
- Agent session-log parsers (Claude Code / Codex / Cursor) to attach intent & unverified paths.
- Multi-line pattern rules (e.g., multi-line empty `catch (e) {\n}`).

## Explicit Non-Goals

- Full side-by-side TUI diff viewer (don't compete with `delta`, `difftastic`, or `omnidiff`).
- Built-in LLM calls, prompts, or API keys in core.
- Hosted dashboard or PR commenting daemon.
