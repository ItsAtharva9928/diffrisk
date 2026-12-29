# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.1.x` (latest release) | Yes |
| `< 0.1.0` | No |

## Reporting a Vulnerability

Please do **not** open a public GitHub issue for security vulnerabilities (especially risk-gate bypasses in `action.yml`, `.diffrisk.toml` loading, or rule matching).

Report privately via **GitHub Private Vulnerability Reporting**:

1. Open <https://github.com/ItsAtharva9928/diffrisk/security/advisories/new>.
2. Include:
   - Affected version (`diffrisk --version` or Action SHA/tag).
   - Minimal reproducible unified diff and `.diffrisk.toml` (if any).
   - Exact command or `action.yml` inputs.
   - Expected vs actual risk tier, score, and exit code.

## Response Process

- This is a solo-maintained open-source project; expect a best-effort initial acknowledgment within **7 days**.
- Valid fixes are shipped via a patch release (`v0.1.x`), documented in `CHANGELOG.md`, and credited to the reporter unless anonymity is requested.
