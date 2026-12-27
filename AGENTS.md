# diffrisk — Project Rules & Learning Guide

## Teach-As-You-Build Rule (Always Follow)

The maintainer is building `diffrisk` in Rust to both ship a real OSS tool and learn along the way. Every agent/session working in this repo MUST:

1. **Explain before editing:** Briefly say *what* we are adding, *why* it is needed, and the key Rust concept(s) used (e.g., structs, enums, `Result`, traits, lifetimes, iterators) in plain language.
2. **Build in small, runnable steps:** One cohesive concept or module per step. Avoid dumping the whole app at once.
3. **Explain after editing:** Walk through how the new code works end-to-end and give one small command to run/experiment with (`cargo run ...`, `cargo test ...`).
4. **Be honest about tradeoffs:** Explain *why* a design choice was picked over alternatives (simplicity, speed, contributor friendliness).
5. **Keep docs & code readable:** A newcomer should understand the core in ~15 minutes. Prefer clear names and small functions over clever macros or premature abstractions.

## What `diffrisk` Is

A **deterministic, zero-LLM, MIT-licensed single-binary Rust CLI** that triages PR / git diffs:
- Scores risk (auth, migrations, CI, lockfiles, secret patterns, weakened checks).
- Groups changed files into review chapters (HIGH / MED / LOW) instead of a flat wall of diffs.
- Enforces blast-radius budgets in CI (`--max-risk`, `--max-files`, exit code `1` on fail).
- Checks post-approval commit drift (`diffrisk drift <approved-sha>..HEAD`).
- Works as a `git` subcommand (`git diffrisk`), a pager (`git -c core.pager=diffrisk diff`), and a CI check (`--format json|md`).

### Explicit Non-Goals (Keep Scope Sharp)
- No full side-by-side TUI diff viewer (don't compete with `delta`/`difftastic`/`omnidiff`).
- No built-in LLM calls or API keys anywhere in core.
- No hosted dashboard or PR commenting daemon.

## Planned Layout (v0.1)

```text
diffrisk/
  AGENTS.md           # This file (working rules + learning guide)
  Cargo.toml          # Dependencies & metadata (MIT)
  src/
    main.rs           # CLI arg parsing & exit codes
    diff.rs           # Parse unified git diff text into Rust structs
    classify.rs       # Risk rules (built-in + .diffrisk.toml) & scoring
    metrics.rs        # Blast radius, assertion-to-code ratio, drift overlap
    render.rs         # Terminal summary, Markdown, JSON output
  tests/fixtures/     # Real-world sample .diff files for tests
```

## Build Order (Small Steps)

Full tracked checklist lives in [`ROADMAP.md`](ROADMAP.md). Summary:

1. Install Rust (`rustup`) & run `cargo init` + add MIT `LICENSE`.
2. `diff.rs` — parse a unified diff string into `FileDiff` / `Hunk` structs + unit tests.
3. `classify.rs` — add ~20 starter risk rules (paths + added/removed line patterns) + score explainer (`--explain`).
4. `metrics.rs` — file/line blast radius + assertion-to-code ratio delta.
5. `render.rs` — chaptered terminal output, `--format json`, `--format md`.
6. `main.rs` — wire `git diffrisk`, stdin pager mode, `--max-risk` / `--max-files`, and `drift <sha>..HEAD`.
7. Dogfood on real OSS diffs, calibrate noisy rules, write `README.md` + `CONTRIBUTING.md` + CI.

## Verification

- Run focused checks after each step (`cargo test <module>` or `cargo run -- ...`).
- Same diff input must always produce the same score and output (deterministic).
