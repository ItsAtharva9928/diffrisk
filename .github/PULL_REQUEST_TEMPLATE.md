## Summary

<!-- What changed and why? Keep PRs focused (one rule, fix, fixture, or adapter per PR). -->

## Verification

<!-- Paste the commands you ran and their result (e.g. cargo test, CLI smoke run). -->

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Checklist

- [ ] PR title follows Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `ci:`, `chore:`).
- [ ] Focused scope (one rule, fix, fixture, or adapter per PR).
- [ ] No LLM calls, API keys, or network dependencies added to core scoring.
- [ ] New dependencies justified (keep `Cargo.toml` lean).
- [ ] Unit/integration tests added, including false-positive cases for rule changes.
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` pass.
- [ ] Docs updated if CLI flags or `.diffrisk.toml` fields changed.
