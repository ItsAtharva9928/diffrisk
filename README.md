# diffrisk

Deterministic, zero-LLM PR risk gate and chaptered git diff reviewer.

[![CI](https://github.com/ItsAtharva9928/diffrisk/actions/workflows/ci.yml/badge.svg)](https://github.com/ItsAtharva9928/diffrisk/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

`diffrisk` reads a unified git diff and gives you the same answer on every run: which files carry real risk (auth, migrations, CI supply chain, secret patterns, weakened guards), grouped into review chapters instead of a flat wall of hunks, with optional CI blast-radius budgets.

## Example

```console
$ diffrisk --file tests/fixtures/sample.diff --explain --max-risk med
RISK: HIGH (score 60/100) | 3 file(s), +4/-3 (churn 7)
ASSERTIONS: +0 / -0 vs 4 prod line(s) (ratio 0.00)
BUDGET: FAIL (risk HIGH exceeds max-risk MED)

  [HIGH]  60  [MOD] src/auth.rs (auth / security, +1/-1)
         +40  auth, crypto, or access-control path changed (path/auth)
         +20  removed more guard checks than added (1 removed vs 0 added) (line/removed-guard)

  [MED ]  45  [DEL] old_config.toml (config / env, +0/-2)
         +30  runtime config, env, or infra file changed (path/config)
         +15  config or env file was deleted (status/deleted-config)

  [MED ]  35  [ADD] migrations/0001_init.sql (schema / migrations, +3/-0)
         +35  database schema or migration changed (path/migration)
# exit code 1
```

## Install

Requires no runtime, API keys, or LLM provider.

**From source (Cargo):**

```bash
cargo install --git https://github.com/ItsAtharva9928/diffrisk
```

**Prebuilt release binary:**

Release archives (`tar.gz` / `zip`) and `SHA256SUMS.txt` are published on tagged `v*` releases for:
- Linux: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`
- macOS: `aarch64-apple-darwin`, `x86_64-apple-darwin`
- Windows: `x86_64-pc-windows-msvc`

**Local clone:**

```bash
git clone https://github.com/ItsAtharva9928/diffrisk
cd diffrisk
cargo build --release
```

## Usage

```bash
# Review current git diff
diffrisk

# Review a revision range (or use as a git subcommand once on $PATH)
diffrisk origin/main...HEAD
git diffrisk origin/main...HEAD

# Read from a saved diff file
diffrisk --file path/to/changes.diff

# Pipe git diff / use as a pager
git diff | diffrisk --explain
git -c core.pager=diffrisk diff

# Output formats: text (default), json, md
diffrisk --format text --explain origin/main...HEAD
diffrisk --format json origin/main...HEAD
diffrisk --format md --explain origin/main...HEAD

# CI blast-radius gates (exit code 1 when exceeded)
diffrisk --max-risk med --max-files 20 origin/main...HEAD

# Custom config path (defaults to ./.diffrisk.toml if present)
diffrisk --config path/to/.diffrisk.toml origin/main...HEAD

# List all built-in and custom rules (with active config overrides)
diffrisk rules
diffrisk rules --format json

# Check post-approval commit drift (exits 1 if MED/HIGH files changed)
diffrisk drift <approved-sha>..HEAD
diffrisk drift <approved-sha>..HEAD --format md
```

### Flags & Exit Codes

- `diffrisk [rev_range]` — optional revision range passed to `git diff`.
- `--file <path>` — read unified diff text from a file instead of git or stdin.
- `--format <text|json|md>` — output format (default `text`).
- `--explain` — show exact `rule_id` and point breakdown for each finding.
- `--max-risk <low|med|high>` — fail with exit code `1` if overall diff risk exceeds the threshold.
- `--max-files <n>` — fail with exit code `1` if changed files exceed `n`.
- `--config <path>` — load an alternate `.diffrisk.toml` file.
- `diffrisk rules [--format text|json]` — inspect the built-in catalog and custom rules.
- `diffrisk drift <range> [--format text|json|md]` — inspect post-approval drift over `<range>`.

Input precedence: `--file` -> `[rev_range]` -> piped stdin -> `git diff`.
Exit code `0` on pass; `1` on budget failure, risky drift, or invalid input/config.

### How Scoring Works

- **24 built-in rules** (8 path, 3 status, 13 line) grouped across **9 review chapters** (`auth / security`, `schema / migrations`, `ci / workflows`, `dependencies`, `config / env`, `logic`, `tests`, `generated`, `docs`).
- **Tiers:** `LOW` (`0–24`), `MED` (`25–59`), `HIGH` (`60–100`).
- **Diff score = highest file score:** 50 doc edits never disguise a single `HIGH`-risk auth change.
- **Metrics:** file/line blast radius, churn, and assertion-to-code ratio delta (TS/JS, Python, Go, Rust).

## GitHub Action

Use [`action.yml`](action.yml) as a composite step (pin to a full 40-char commit SHA):

```yaml
permissions:
  contents: read

steps:
  - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4
    with:
      fetch-depth: 0

  - name: Check diff risk
    id: diffrisk
    uses: ItsAtharva9928/diffrisk@<40-char-commit-sha>
    with:
      base: ${{ github.event.pull_request.base.sha }}
      head: ${{ github.event.pull_request.head.sha }}
      format: md
      explain: "true"
      max-risk: med
      max-files: "25"
      # config: .diffrisk.toml
      # version: latest
```

The action downloads the matching release binary when available (verifying `SHA256SUMS.txt`), falls back to building from source with `cargo build --release` when no release binary is available, writes the rendered report to `outputs.report-path`, and appends Markdown output to `$GITHUB_STEP_SUMMARY`.

## Configuration (`.diffrisk.toml`)

Optional. Loaded automatically from `./.diffrisk.toml` or via `--config <path>`. Unknown fields are rejected (`deny_unknown_fields`) to catch typos early.

In CI (`action.yml`), in-repo config is loaded from the **base ref** (or defaults if missing on base) so a PR cannot modify `.diffrisk.toml` to bypass its own gate. Changes to `.diffrisk.toml` (or the active `--config` path) are also always scored with protected rule `path/diffrisk-config` (`HIGH`, `60`) and cannot be hidden by `ignore`, `disable`, or `[weights]`.

```toml
# Skip paths completely (supports trailing "/", leading "*.", or substring)
ignore = ["vendor/", "*.gen.ts"]

# Suppress noisy built-in or custom rule IDs
disable = ["line/error-swallow"]

# Override default point weights by rule ID
[weights]
"path/auth" = 55
"path/ci" = 40

# Add team-specific rules (needs at least one path_contains or line_contains)
[[rules]]
id = "custom/prod-host"
points = 35
summary = "hardcoded prod API endpoint"
line_contains = ["api.prod.internal"]

[[rules]]
id = "custom/billing-path"
points = 40
summary = "billing logic changed"
path_contains = ["billing/", "stripe"]
```

## Why not CodeRabbit / sem / omnidiff?

| Tool | Approach | License | CI budget gate | Git-pager native | Best for |
| --- | --- | --- | --- | --- | --- |
| **`diffrisk`** | Deterministic rules, zero LLM | MIT | Yes (`--max-risk`, `--max-files`, exit `1`) | Yes (`core.pager=diffrisk`) | Fast PR risk triage, review chapters, drift gates |
| **CodeRabbit** | LLM-based review bot | Proprietary / SaaS | No (advisory comments) | No | Natural-language PR comments & suggestions |
| **`sem`** | Entity / semantic AST diff | Multi-licensed (incl. MIT) | No | No | Inspecting changed symbols/entities semantically |
| **`omnidiff`** | Structural / content-aware diff | AGPL-3.0 (commercial option) | No | Diff viewer focus | Deep structural diff reading |

Use `diffrisk` alongside diff viewers (`delta`, `difftastic`, `omnidiff`) or semantic tools (`sem`): `diffrisk` decides *what to inspect first and whether CI should block*, not how to render side-by-side hunks.

## Explicit Non-Goals

- No full side-by-side TUI diff viewer (use `delta`, `difftastic`, or `omnidiff`).
- No built-in LLM calls, prompts, or API keys in core.
- No hosted dashboard or PR commenting daemon.

## Docs

- [`ROADMAP.md`](ROADMAP.md) — completed v0.1 milestones and v0.2 plans
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — 1-file-per-rule/adapter guide, checks, and `good first issue` ideas
- [`AGENTS.md`](AGENTS.md) — repository rules and teach-as-you-build notes
- [`SECURITY.md`](SECURITY.md) — private vulnerability reporting and supported versions
- [`CHANGELOG.md`](CHANGELOG.md) — release notes by version
