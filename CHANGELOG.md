# Changelog

All notable changes to `diffrisk` are documented here. Format follows [Conventional Commits](https://www.conventionalcommits.org/).

## v0.1.1 — 2026-12-29

### Security & Bug Fixes
- Load in-repo config from `BASE_REF` in `action.yml` (rejecting symlinks, Windows drive letters, escaping relative paths, and in-workspace absolute paths), and protect `.diffrisk.toml` / active `--config` (including renames and `DIFFRISK_PROTECTED_CONFIG`) via un-suppressible `path/diffrisk-config` (`HIGH`, `60`) (`#6`, credited to Yash Parmar) (`f5fcfd5`).
- Tighten `line/unsafe-exec` to skip DB handle `.exec()` calls and enforce word boundaries and whitespace variants (`#8`) (`f5fcfd5`).
- Surface empty `catch {}` / `catch { }` / `catch (err) {}` / `.catch(() => {})` / Python `except ...: pass` at `MED` (`25`) while ignoring inline comments and quoted strings (`#11`) (`f5fcfd5`).
- Flag very low assertion-to-code ratios (`< 0.05` when `prod_lines_added >= 20`, not only `0.00`) (`#12`) (`f5fcfd5`).

### Features
- Add `line/sql-rls-privilege` (`35`) for SQL `SECURITY DEFINER`, RLS policy changes, `BYPASSRLS`, `SUPERUSER`, and `GRANT` rules outside SQL comments (`#7`) (`f5fcfd5`).
- Surface `dependencies` (manifests and `[large lockfile]` at `>= 500` churn) explicitly in text and Markdown reports even when `path/lockfile` is disabled or `>8` dependency files change (`#10`) (`f5fcfd5`).
- Expand built-in rule catalog from 22 to 24 rules; `diffrisk rules` now shows protected rules as active at default weight (`f5fcfd5`).

### Docs
- Align `ROADMAP.md` around the embeddable risk-engine strategy and document the standard PR/squash-merge loop in `AGENTS.md` (`f5fcfd5`).
- Add Conventional Commits guide and `.github/PULL_REQUEST_TEMPLATE.md` (`c8810f3`).
- Mark `v0.1.0` released in `ROADMAP.md` (`4156673`).

## v0.1.0 — 2026-12-28

- Initial MIT-licensed, deterministic, zero-LLM single-binary Rust CLI release: unified diff parser, 22 built-in risk rules, `.diffrisk.toml` config, blast-radius/assertion/drift metrics, `text`/`json`/`md` renderers, CI budget gates, composite GitHub Action, and 5-target release archives with `SHA256SUMS.txt` (`1668d16`).
