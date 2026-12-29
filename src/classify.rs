//! Deterministic risk rules and scoring for parsed `FileDiff` entries.

use crate::config::Config;
use crate::diff::{DiffLine, FileDiff, FileStatus};

/// Metadata for a single built-in risk rule (single source of truth for IDs and weights).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleInfo {
    pub id: &'static str,
    pub points: u16,
    pub summary: &'static str,
}

/// All 24 built-in risk rules, grouped by check type.
pub const RULES: &[RuleInfo] = &[
    // Path rules (8)
    RuleInfo {
        id: "path/diffrisk-config",
        points: 60,
        summary: "diffrisk risk-gate config changed (protected, cannot be suppressed)",
    },
    RuleInfo {
        id: "path/auth",
        points: 40,
        summary: "auth, crypto, or access-control path changed",
    },
    RuleInfo {
        id: "path/migration",
        points: 35,
        summary: "database schema or migration changed",
    },
    RuleInfo {
        id: "path/ci",
        points: 35,
        summary: "CI workflow or container definition changed",
    },
    RuleInfo {
        id: "path/config",
        points: 30,
        summary: "runtime config, env, or infra file changed",
    },
    RuleInfo {
        id: "path/manifest",
        points: 20,
        summary: "dependency manifest changed",
    },
    RuleInfo {
        id: "path/lockfile",
        points: 20,
        summary: "dependency lockfile changed",
    },
    RuleInfo {
        id: "path/script",
        points: 20,
        summary: "shell or automation script changed",
    },
    // Status rules (3)
    RuleInfo {
        id: "status/deleted-auth",
        points: 25,
        summary: "auth or security file was deleted",
    },
    RuleInfo {
        id: "status/deleted-migration",
        points: 25,
        summary: "schema or migration file was deleted",
    },
    RuleInfo {
        id: "status/deleted-config",
        points: 15,
        summary: "config or env file was deleted",
    },
    // Line rules (13)
    RuleInfo {
        id: "line/possible-secret",
        points: 45,
        summary: "added line matches a hardcoded secret or private-key pattern",
    },
    RuleInfo {
        id: "line/security-bypass",
        points: 40,
        summary: "added flag disables TLS or auth verification",
    },
    RuleInfo {
        id: "line/ci-pr-target",
        points: 40,
        summary: "CI uses `pull_request_target` trigger (secret-exposure risk)",
    },
    RuleInfo {
        id: "line/ci-write-all",
        points: 25,
        summary: "CI grants `permissions: write-all`",
    },
    RuleInfo {
        id: "line/ci-unpinned-action",
        points: 20,
        summary: "GitHub Action uses a mutable tag/branch instead of a 40-char commit SHA",
    },
    RuleInfo {
        id: "line/sql-destructive",
        points: 35,
        summary: "SQL drops a table/column/schema/database or truncates data",
    },
    RuleInfo {
        id: "line/sql-no-lock-timeout",
        points: 30,
        summary: "SQL DDL added without `lock_timeout` (lock-queue risk)",
    },
    RuleInfo {
        id: "line/sql-rls-privilege",
        points: 35,
        summary: "SQL changes row-level security policies, SECURITY DEFINER, or grants",
    },
    RuleInfo {
        id: "line/unsafe-exec",
        points: 35,
        summary: "added dynamic execution or `unsafe` block",
    },
    RuleInfo {
        id: "line/sql-string-interp",
        points: 30,
        summary: "SQL statement appears to interpolate or concatenate strings",
    },
    RuleInfo {
        id: "line/cors-wildcard",
        points: 25,
        summary: "CORS configuration allows wildcard origin `*`",
    },
    RuleInfo {
        id: "line/error-swallow",
        points: 25,
        summary: "empty catch or silent `except: pass` swallows errors",
    },
    RuleInfo {
        id: "line/removed-guard",
        points: 20,
        summary: "removed more guard checks than added",
    },
];

/// Overall risk tier for a file or an entire diff.
///
/// Deriving `PartialOrd` + `Ord` lets Rust compare variants in declaration order:
/// `Low < Medium < High`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            RiskLevel::Low => "LOW",
            RiskLevel::Medium => "MED",
            RiskLevel::High => "HIGH",
        }
    }

    /// Maps a 0..=100 score onto a risk tier.
    pub fn from_score(score: u16) -> Self {
        match score {
            0..=24 => RiskLevel::Low,
            25..=59 => RiskLevel::Medium,
            _ => RiskLevel::High,
        }
    }
}

/// High-level review chapter a changed file belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    AuthSecurity,
    SchemaMigrations,
    CiWorkflow,
    Dependencies,
    ConfigEnv,
    Logic,
    Tests,
    Generated,
    Docs,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::AuthSecurity => "auth / security",
            Category::SchemaMigrations => "schema / migrations",
            Category::CiWorkflow => "ci / workflows",
            Category::Dependencies => "dependencies",
            Category::ConfigEnv => "config / env",
            Category::Logic => "logic",
            Category::Tests => "tests",
            Category::Generated => "generated",
            Category::Docs => "docs",
        }
    }
}

/// One deterministic reason why points were added to a file's risk score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule_id: String,
    pub points: u16,
    pub reason: String,
}

/// Risk assessment for a single changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileAssessment {
    pub path: String,
    pub status: FileStatus,
    pub additions: usize,
    pub deletions: usize,
    pub category: Category,
    pub score: u16,
    pub level: RiskLevel,
    pub findings: Vec<Finding>,
}

/// Risk assessment for a full diff, sorted highest-risk first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffAssessment {
    pub level: RiskLevel,
    pub score: u16,
    pub files: Vec<FileAssessment>,
}

/// Assesses every file in a diff using default rules (no config overrides).
#[allow(dead_code)]
pub fn assess_diff(files: &[FileDiff]) -> DiffAssessment {
    assess_diff_with_config(files, &Config::default())
}

/// Assesses every non-ignored file in a diff using `config` overrides and custom rules.
/// Sorts results deterministically: highest risk tier -> highest score -> alphabetical path.
pub fn assess_diff_with_config(files: &[FileDiff], config: &Config) -> DiffAssessment {
    let mut assessed: Vec<FileAssessment> = files
        .iter()
        .filter(|file| {
            is_protected_file(file, config) || !config.is_ignored(&file.path.to_ascii_lowercase())
        })
        .map(|file| assess_file_with_config(file, config))
        .collect();
    assessed.sort_by(|a, b| {
        b.level
            .cmp(&a.level)
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.path.cmp(&b.path))
    });

    // Using the max file score means 50 doc edits never mask as HIGH risk,
    // while a single HIGH-risk auth change raises the whole diff to HIGH.
    let score = assessed.iter().map(|f| f.score).max().unwrap_or(0);
    let level = RiskLevel::from_score(score);

    DiffAssessment {
        level,
        score,
        files: assessed,
    }
}

/// Scores a single `FileDiff` using default rules (no config overrides).
#[cfg(test)]
pub fn assess_file(file: &FileDiff) -> FileAssessment {
    assess_file_with_config(file, &Config::default())
}

/// Scores a single `FileDiff` using built-in rules plus `config` overrides and custom rules.
pub fn assess_file_with_config(file: &FileDiff, config: &Config) -> FileAssessment {
    let path_lower = file.path.to_ascii_lowercase();
    let is_protected = is_protected_file(file, config);
    let mut findings: Vec<Finding> = Vec::new();

    let (category, skip_code_rules) =
        classify_path(&path_lower, is_protected, config, &mut findings);

    if !skip_code_rules {
        apply_status_rules(file, category, config, &mut findings);
        apply_line_rules(file, &path_lower, category, config, &mut findings);
    }

    apply_custom_rules(file, &path_lower, config, &mut findings);

    let raw_score: u16 = findings.iter().map(|f| f.points).sum();
    let score = raw_score.min(100);
    let level = RiskLevel::from_score(score);

    FileAssessment {
        path: file.path.clone(),
        status: file.status.clone(),
        additions: file.additions(),
        deletions: file.deletions(),
        category,
        score,
        level,
        findings,
    }
}

/// Returns `true` if `rule_id` is protected and cannot be disabled or re-weighted.
pub fn is_protected_rule(rule_id: &str) -> bool {
    rule_id == "path/diffrisk-config"
}

fn is_protected_file(file: &FileDiff, config: &Config) -> bool {
    config.is_protected_config(&file.path.to_ascii_lowercase())
        || file
            .old_path
            .as_deref()
            .is_some_and(|old| config.is_protected_config(&old.to_ascii_lowercase()))
}

/// Assigns a review category from the path and emits path-level risk findings.
/// Returns `(category, skip_code_rules)`.
fn classify_path(
    path: &str,
    is_protected: bool,
    config: &Config,
    findings: &mut Vec<Finding>,
) -> (Category, bool) {
    if is_protected {
        push_protected_rule(findings, "path/diffrisk-config");
        return (Category::ConfigEnv, false);
    }

    if is_generated(path) {
        return (Category::Generated, true);
    }

    if is_lockfile(path) {
        push_rule(findings, config, "path/lockfile", None);
        return (Category::Dependencies, true);
    }

    if is_doc_file(path) {
        return (Category::Docs, true);
    }

    if is_test_file(path) {
        return (Category::Tests, true);
    }

    if is_ci_file(path) {
        push_rule(findings, config, "path/ci", None);
        return (Category::CiWorkflow, false);
    }

    if is_migration_file(path) {
        push_rule(findings, config, "path/migration", None);
        return (Category::SchemaMigrations, false);
    }

    if is_auth_path(path) {
        push_rule(findings, config, "path/auth", None);
        return (Category::AuthSecurity, false);
    }

    if is_dep_manifest(path) {
        push_rule(findings, config, "path/manifest", None);
        return (Category::Dependencies, false);
    }

    if is_config_file(path) {
        push_rule(findings, config, "path/config", None);
        return (Category::ConfigEnv, false);
    }

    if is_script_file(path) {
        push_rule(findings, config, "path/script", None);
        return (Category::Logic, false);
    }

    (Category::Logic, false)
}

fn apply_status_rules(
    file: &FileDiff,
    category: Category,
    config: &Config,
    findings: &mut Vec<Finding>,
) {
    if file.status == FileStatus::Deleted {
        match category {
            Category::AuthSecurity => push_rule(findings, config, "status/deleted-auth", None),
            Category::SchemaMigrations => {
                push_rule(findings, config, "status/deleted-migration", None)
            }
            Category::ConfigEnv => push_rule(findings, config, "status/deleted-config", None),
            _ => {}
        }
    }
}

fn apply_line_rules(
    file: &FileDiff,
    path_lower: &str,
    category: Category,
    config: &Config,
    findings: &mut Vec<Finding>,
) {
    // Store `(original, lowercase)` for added lines so case-sensitive checks
    // like `AKIA` stay sharp without duplicating allocations elsewhere.
    let mut added_lines: Vec<(&str, String)> = Vec::new();
    let mut removed_lines: Vec<String> = Vec::new();

    for hunk in &file.hunks {
        for line in &hunk.lines {
            match line {
                DiffLine::Added(text) => {
                    added_lines.push((text.as_str(), text.to_ascii_lowercase()));
                }
                DiffLine::Removed(text) => removed_lines.push(text.to_ascii_lowercase()),
                DiffLine::Context(_) => {}
            }
        }
    }

    // Secrets & credential leaks.
    if added_lines
        .iter()
        .any(|(raw, lower)| looks_like_secret(raw, lower))
    {
        push_rule(findings, config, "line/possible-secret", None);
    }

    // Explicit TLS/auth verification bypass flags.
    let bypass_flags = [
        "verify=false",
        "rejectunauthorized: false",
        "insecure_skip_verify",
        "dangerously_skip",
        "skip_verify",
        "disable_auth",
    ];
    if added_lines
        .iter()
        .any(|(_, lower)| bypass_flags.iter().any(|pat| lower.contains(pat)))
    {
        push_rule(findings, config, "line/security-bypass", None);
    }

    // Dynamic execution and `unsafe` blocks (outside comments and DB handle `.exec()`).
    if added_lines
        .iter()
        .any(|(_, lower)| !is_comment(lower) && has_unsafe_exec(lower))
    {
        push_rule(findings, config, "line/unsafe-exec", None);
    }

    // CI supply-chain rules.
    if category == Category::CiWorkflow {
        if added_lines
            .iter()
            .any(|(_, lower)| lower.contains("pull_request_target"))
        {
            push_rule(findings, config, "line/ci-pr-target", None);
        }

        if added_lines
            .iter()
            .any(|(_, lower)| has_write_all_permissions(lower))
        {
            push_rule(findings, config, "line/ci-write-all", None);
        }

        if path_lower.starts_with(".github/workflows/")
            && added_lines
                .iter()
                .any(|(raw, _)| is_unpinned_github_action(raw))
        {
            push_rule(findings, config, "line/ci-unpinned-action", None);
        }
    }

    // SQL migration safety rules.
    if path_lower.ends_with(".sql") || category == Category::SchemaMigrations {
        let has_destructive = added_lines.iter().any(|(_, lower)| {
            if is_comment(lower) {
                return false;
            }
            let norm = collapse_ws(&strip_sql_block_comments(lower));
            !norm.is_empty()
                && !is_comment(&norm)
                && (norm.contains("drop table")
                    || norm.contains("drop column")
                    || norm.contains("truncate table")
                    || norm.contains("drop schema")
                    || norm.contains("drop database"))
        });
        if has_destructive {
            push_rule(findings, config, "line/sql-destructive", None);
        }

        let has_ddl = added_lines.iter().any(|(_, lower)| {
            if is_comment(lower) {
                return false;
            }
            let norm = collapse_ws(&strip_sql_block_comments(lower));
            !norm.is_empty()
                && !is_comment(&norm)
                && (norm.contains("alter table")
                    || norm.contains("drop table")
                    || norm.contains("drop column")
                    || norm.contains("truncate "))
        });
        let sets_lock_timeout = added_lines
            .iter()
            .any(|(_, lower)| lower.contains("lock_timeout"));
        if has_ddl && !sets_lock_timeout {
            push_rule(findings, config, "line/sql-no-lock-timeout", None);
        }

        let has_rls_privilege = added_lines.iter().any(|(_, lower)| {
            if is_comment(lower) {
                return false;
            }
            let norm = collapse_ws(&strip_sql_block_comments(lower));
            !norm.is_empty()
                && !is_comment(&norm)
                && (norm.contains("security definer")
                    || norm.contains("disable row level security")
                    || norm.contains("no force row level security")
                    || norm.contains("drop policy")
                    || norm.contains("create policy")
                    || norm.contains("alter policy")
                    || norm.contains("bypassrls")
                    || norm.contains("superuser")
                    || norm.contains("grant all")
                    || norm.contains("grant execute")
                    || (norm.contains("grant ")
                        && (norm.contains("to anon") || norm.contains("to public"))))
        });
        if has_rls_privilege {
            push_rule(findings, config, "line/sql-rls-privilege", None);
        }
    }

    // SQL injection heuristic (outside comments).
    if added_lines
        .iter()
        .any(|(_, lower)| !is_comment(lower) && looks_like_sql_interp(lower))
    {
        push_rule(findings, config, "line/sql-string-interp", None);
    }

    // Wildcard CORS origin.
    if added_lines
        .iter()
        .any(|(_, lower)| !is_comment(lower) && is_cors_wildcard(lower))
    {
        push_rule(findings, config, "line/cors-wildcard", None);
    }

    // Single-line swallowed errors (`catch {}`, `except: pass`).
    if added_lines
        .iter()
        .any(|(_, lower)| !is_comment(lower) && is_error_swallow(lower))
    {
        push_rule(findings, config, "line/error-swallow", None);
    }

    // Removed boolean guard without an equivalent added guard.
    let removed_guards = removed_lines.iter().filter(|l| has_guard_token(l)).count();
    let added_guards = added_lines
        .iter()
        .filter(|(_, lower)| has_guard_token(lower))
        .count();
    if removed_guards > added_guards {
        push_rule(
            findings,
            config,
            "line/removed-guard",
            Some(format!(
                "removed more guard checks than added ({removed_guards} removed vs {added_guards} added)"
            )),
        );
    }
}

/// Applies team-defined `[[rules]]` from `.diffrisk.toml`.
fn apply_custom_rules(
    file: &FileDiff,
    path_lower: &str,
    config: &Config,
    findings: &mut Vec<Finding>,
) {
    if config.rules.is_empty() {
        return;
    }

    let added_lower: Vec<String> = file
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter_map(|line| match line {
            DiffLine::Added(text) => Some(text.to_ascii_lowercase()),
            _ => None,
        })
        .collect();

    for rule in &config.rules {
        if config.is_disabled(&rule.id) {
            continue;
        }
        let path_hit = rule
            .path_contains
            .iter()
            .any(|pat| path_lower.contains(&pat.to_ascii_lowercase()));
        let line_hit = rule.line_contains.iter().any(|pat| {
            let needle = pat.to_ascii_lowercase();
            added_lower.iter().any(|line| line.contains(&needle))
        });

        if path_hit || line_hit {
            findings.push(Finding {
                rule_id: rule.id.clone(),
                points: config.weight_for(&rule.id, rule.points),
                reason: rule.summary.clone(),
            });
        }
    }
}

/// Pushes a protected rule unconditionally so config `disable` or `[weights]`
/// cannot silence or downgrade edits to the risk-gate config itself.
fn push_protected_rule(findings: &mut Vec<Finding>, rule_id: &'static str) {
    let info = RULES
        .iter()
        .find(|r| r.id == rule_id)
        .expect("rule_id must exist in RULES");
    findings.push(Finding {
        rule_id: info.id.to_string(),
        points: info.points,
        reason: info.summary.to_string(),
    });
}

/// Looks up rule ID/points/default summary from `RULES` so weights never drift,
/// honoring `.diffrisk.toml` disables and weight overrides.
fn push_rule(
    findings: &mut Vec<Finding>,
    config: &Config,
    rule_id: &'static str,
    custom_reason: Option<String>,
) {
    if config.is_disabled(rule_id) {
        return;
    }
    let info = RULES
        .iter()
        .find(|r| r.id == rule_id)
        .expect("rule_id must exist in RULES");
    findings.push(Finding {
        rule_id: info.id.to_string(),
        points: config.weight_for(info.id, info.points),
        reason: custom_reason.unwrap_or_else(|| info.summary.to_string()),
    });
}

/// Splits a path on `/`, `_`, `-`, and `.` so `auth` matches `src/auth.rs`
/// but does NOT falsely match `src/author.rs`.
fn has_segment(path: &str, keywords: &[&str]) -> bool {
    path.split(['/', '_', '-', '.'])
        .any(|seg| keywords.contains(&seg))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_comment(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("--")
}

fn is_generated(path: &str) -> bool {
    path.contains("/dist/")
        || path.contains("/generated/")
        || path.ends_with(".min.js")
        || path.ends_with(".min.css")
        || path.ends_with(".pb.go")
        || path.ends_with("_pb2.py")
        || path.ends_with(".snap")
}

pub(crate) fn is_lockfile(path: &str) -> bool {
    matches!(
        file_name(path),
        "cargo.lock"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "uv.lock"
            | "poetry.lock"
            | "go.sum"
    )
}

fn is_doc_file(path: &str) -> bool {
    path.ends_with(".md")
        || path.ends_with(".mdx")
        || path.ends_with(".rst")
        || path.ends_with(".txt")
        || matches!(file_name(path), "license" | "license.md" | "changelog")
}

fn is_test_file(path: &str) -> bool {
    path.starts_with("tests/")
        || path.contains("/tests/")
        || path.contains("/__tests__/")
        || path.ends_with("_test.rs")
        || path.ends_with("_test.go")
        || path.contains(".test.")
        || path.contains(".spec.")
}

fn is_ci_file(path: &str) -> bool {
    path.starts_with(".github/workflows/")
        || path.starts_with(".github/actions/")
        || path.starts_with(".circleci/")
        || file_name(path) == ".gitlab-ci.yml"
        || file_name(path).starts_with("dockerfile")
        || file_name(path).starts_with("docker-compose")
        || file_name(path) == "compose.yml"
        || file_name(path) == "compose.yaml"
}

fn is_migration_file(path: &str) -> bool {
    path.ends_with(".sql") || has_segment(path, &["migration", "migrations", "schema"])
}

fn is_auth_path(path: &str) -> bool {
    has_segment(
        path,
        &[
            "auth",
            "oauth",
            "jwt",
            "session",
            "sessions",
            "permission",
            "permissions",
            "rbac",
            "acl",
            "crypto",
            "secret",
            "secrets",
            "security",
            "policy",
            "middleware",
        ],
    )
}

fn is_dep_manifest(path: &str) -> bool {
    matches!(
        file_name(path),
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "go.mod"
            | "gemfile"
            | "requirements.txt"
    )
}

fn is_config_file(path: &str) -> bool {
    let name = file_name(path);
    name == ".env"
        || name.starts_with(".env.")
        || path.ends_with(".tf")
        || path.ends_with(".tfvars")
        || has_segment(path, &["config", "settings", "terraform", "k8s", "helm"])
}

fn is_script_file(path: &str) -> bool {
    path.ends_with(".sh")
        || path.ends_with(".bash")
        || path.ends_with(".ps1")
        || path.ends_with(".bat")
}

fn looks_like_secret(raw: &str, lower: &str) -> bool {
    raw.contains("AKIA")
        || lower.contains("begin private key")
        || lower.contains("aws_secret_access_key")
        || lower.contains("ghp_")
        || lower.contains("github_pat_")
        || lower.contains("sk-proj-")
        || lower.contains("sk-ant-")
}

fn has_write_all_permissions(lower: &str) -> bool {
    let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("permissions:write-all")
}

fn is_unpinned_github_action(raw: &str) -> bool {
    let trimmed = raw.trim().strip_prefix("- ").unwrap_or(raw.trim());
    let Some(rest) = trimmed.strip_prefix("uses:") else {
        return false;
    };
    let target = rest
        .split('#')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '"' || c == '\'');
    if target.is_empty() || target.starts_with("./") || target.starts_with("docker://") {
        return false;
    }
    let Some((_, git_ref)) = target.rsplit_once('@') else {
        return true;
    };
    !(git_ref.len() == 40 && git_ref.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn looks_like_sql_interp(lower: &str) -> bool {
    let has_sql = lower.contains("select ")
        || lower.contains("insert into ")
        || lower.contains("update ")
        || lower.contains("delete from ");
    let has_interp = lower.contains("f\"")
        || lower.contains("f'")
        || lower.contains("${")
        || lower.contains("\" +")
        || lower.contains("+ \"")
        || lower.contains("' +")
        || lower.contains("+ '")
        || lower.contains(".format(");
    has_sql && has_interp
}

fn is_cors_wildcard(lower: &str) -> bool {
    let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
    (compact.contains("access-control-allow-origin") && compact.contains('*'))
        || compact.contains("allow_origins=[\"*\"]")
        || compact.contains("allow_origins=['*']")
        || compact.contains("origin:\"*\"")
        || compact.contains("origin:'*'")
}

fn collapse_ws(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_sql_block_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("*/") else {
            return out;
        };
        out.push(' ');
        rest = &after_open[end + 2..];
    }
    out.push_str(rest);
    out
}

fn strip_comments_and_strings(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut quote: Option<char> = None;

    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' {
                let _ = chars.next();
            } else if c == q {
                quote = None;
                out.push(' ');
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            '/' if chars.peek() == Some(&'/') => break,
            '#' => break,
            _ => out.push(c),
        }
    }
    out
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn has_word_boundary_before(before: &str) -> bool {
    before.chars().next_back().is_none_or(|c| !is_ident_char(c))
}

fn has_call(line: &str, name: &str, mut allow: impl FnMut(&str) -> bool) -> bool {
    let mut offset = 0;
    while let Some(rel) = line[offset..].find(name) {
        let start = offset + rel;
        let after = start + name.len();
        let before = &line[..start];
        offset = after;
        if !has_word_boundary_before(before) {
            continue;
        }
        if !line[after..].trim_start().starts_with('(') {
            continue;
        }
        if !allow(before) {
            return true;
        }
    }
    false
}

fn has_keyword_before(line: &str, kw: &str, next: impl Fn(&str) -> bool) -> bool {
    let mut offset = 0;
    while let Some(rel) = line[offset..].find(kw) {
        let start = offset + rel;
        let after = start + kw.len();
        offset = after;
        if has_word_boundary_before(&line[..start]) && next(&line[after..]) {
            return true;
        }
    }
    false
}

fn has_unsafe_exec(lower: &str) -> bool {
    if lower.contains("child_process")
        || has_call(lower, "eval", |_| false)
        || has_call(lower, "os.system", |_| false)
        || has_keyword_before(lower, "unsafe", |rest| rest.trim_start().starts_with('{'))
        || has_keyword_before(lower, "new", |rest| {
            let trimmed = rest.trim_start();
            trimmed.len() < rest.len()
                && trimmed
                    .strip_prefix("function")
                    .is_some_and(|after| after.trim_start().starts_with('('))
        })
        || has_keyword_before(lower, "shell", |rest| {
            rest.trim_start()
                .strip_prefix('=')
                .and_then(|after| after.trim_start().strip_prefix("true"))
                .is_some_and(|tail| tail.chars().next().is_none_or(|c| !is_ident_char(c)))
        })
    {
        return true;
    }

    const DB_HANDLES: &[&str] = &[
        "db",
        "database",
        "sqlite",
        "sqlite3",
        "conn",
        "connection",
        "pool",
        "tx",
        "trx",
        "cursor",
        "stmt",
        "prisma",
        "knex",
        "sql",
    ];
    has_call(lower, "exec", |before| {
        let Some(without_dot) = before.strip_suffix('.') else {
            return false;
        };
        let ident = without_dot
            .rsplit(|c: char| !is_ident_char(c))
            .next()
            .unwrap_or("")
            .trim_start_matches('_');
        DB_HANDLES.contains(&ident)
            || ["_db", "_conn", "_pool", "_sqlite"]
                .iter()
                .any(|suffix| ident.ends_with(suffix))
    })
}

fn is_error_swallow(lower: &str) -> bool {
    let stripped = strip_comments_and_strings(lower);
    let trimmed = stripped.trim();
    if let Some(after_except) = trimmed.strip_prefix("except")
        && after_except.starts_with(|c: char| c == ':' || c.is_ascii_whitespace())
        && let Some(before_pass) = after_except.strip_suffix("pass")
        && before_pass.trim_end().ends_with(':')
    {
        return true;
    }

    let compact: String = stripped.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("catch{}") {
        return true;
    }

    let mut rest = compact.as_str();
    while let Some(idx) = rest.find("catch(") {
        let after_open = &rest[idx + "catch(".len()..];
        let mut depth = 1usize;
        let mut close_idx = None;
        for (i, ch) in after_open.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close_idx = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close_idx else {
            break;
        };
        if after_open[close + 1..].starts_with("{}") || after_open[..close].ends_with("=>{}") {
            return true;
        }
        rest = &after_open[close + 1..];
    }
    false
}

fn has_guard_token(line: &str) -> bool {
    line.contains("&&")
        || line.contains("if ")
        || line.contains("require(")
        || line.contains("assert!")
        || line.contains("assert(")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_diff;
    use std::collections::HashSet;

    fn make_single_file_diff(path: &str, added: &[&str], removed: &[&str]) -> FileDiff {
        let mut raw = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n");
        raw.push_str("@@ -1,1 +1,1 @@\n");
        for r in removed {
            raw.push('-');
            raw.push_str(r);
            raw.push('\n');
        }
        for a in added {
            raw.push('+');
            raw.push_str(a);
            raw.push('\n');
        }
        parse_diff(&raw).into_iter().next().expect("one file")
    }

    fn make_deleted_file_diff(path: &str) -> FileDiff {
        let raw = format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-x\n"
        );
        parse_diff(&raw).into_iter().next().expect("one file")
    }

    #[test]
    fn rule_catalog_has_at_least_20_unique_rules() {
        assert!(
            RULES.len() >= 20,
            "expected >=20 rules, got {}",
            RULES.len()
        );
        let ids: HashSet<&str> = RULES.iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), RULES.len(), "duplicate rule id in RULES");
    }

    #[test]
    fn empty_diff_is_low_zero() {
        let result = assess_diff(&[]);
        assert_eq!(result.level, RiskLevel::Low);
        assert_eq!(result.score, 0);
        assert!(result.files.is_empty());
    }

    #[test]
    fn classifies_sample_fixture_and_sorts_high_first() {
        let raw = include_str!("../tests/fixtures/sample.diff");
        let files = parse_diff(raw);
        let result = assess_diff(&files);

        assert_eq!(result.level, RiskLevel::High);
        assert_eq!(result.score, 60);
        assert_eq!(result.files.len(), 3);

        let auth = &result.files[0];
        assert_eq!(auth.path, "src/auth.rs");
        assert_eq!(auth.category, Category::AuthSecurity);
        assert_eq!(auth.level, RiskLevel::High);
        assert_eq!(auth.score, 60);
        assert!(auth.findings.iter().any(|f| f.rule_id == "path/auth"));
        assert!(
            auth.findings
                .iter()
                .any(|f| f.rule_id == "line/removed-guard")
        );

        let cfg = &result.files[1];
        assert_eq!(cfg.path, "old_config.toml");
        assert_eq!(cfg.category, Category::ConfigEnv);
        assert_eq!(cfg.level, RiskLevel::Medium);
        assert_eq!(cfg.score, 45);

        let migration = &result.files[2];
        assert_eq!(migration.path, "migrations/0001_init.sql");
        assert_eq!(migration.category, Category::SchemaMigrations);
        assert_eq!(migration.level, RiskLevel::Medium);
        assert_eq!(migration.score, 35);
    }

    #[test]
    fn docs_tests_and_author_filename_avoid_false_auth_high() {
        let doc = make_single_file_diff("docs/auth.md", &["eval(foo)"], &[]);
        let author = make_single_file_diff("src/author.rs", &["let name = \"akia\";"], &[]);
        let test = make_single_file_diff("tests/auth_test.rs", &["let ok = true;"], &[]);

        for file in [doc, author, test] {
            let a = assess_file(&file);
            assert_eq!(a.level, RiskLevel::Low, "unexpected risk for {}", a.path);
            assert_eq!(a.score, 0);
        }
    }

    #[test]
    fn detects_ci_supply_chain_and_secret_rules() {
        let file = make_single_file_diff(
            ".github/workflows/ci.yml",
            &[
                "on: pull_request_target",
                "permissions: write-all",
                "  - uses: actions/checkout@v4 # mutable tag",
                "  - uses: actions/setup-node@b4ffde65f46336ab88eb53be808477a3936bae11 # v4",
                "TOKEN: ghp_exampletoken123456",
            ],
            &[],
        );
        let a = assess_file(&file);
        assert_eq!(a.category, Category::CiWorkflow);
        assert_eq!(a.level, RiskLevel::High);
        assert_eq!(a.score, 100);
        for id in [
            "path/ci",
            "line/ci-pr-target",
            "line/ci-write-all",
            "line/ci-unpinned-action",
            "line/possible-secret",
        ] {
            assert!(
                a.findings.iter().any(|f| f.rule_id == id),
                "missing rule {id}"
            );
        }

        // SHA-pinned action should NOT trigger `line/ci-unpinned-action`.
        let pinned = make_single_file_diff(
            ".github/workflows/release.yml",
            &["  - uses: actions/checkout@b4ffde65f46336ab88eb53be808477a3936bae11 # v4"],
            &[],
        );
        assert!(
            !assess_file(&pinned)
                .findings
                .iter()
                .any(|f| f.rule_id == "line/ci-unpinned-action")
        );
    }

    #[test]
    fn detects_sql_destructive_lock_timeout_and_deleted_migration() {
        let drop_sql = make_single_file_diff("migrations/002.sql", &["DROP TABLE sessions;"], &[]);
        let a_drop = assess_file(&drop_sql);
        assert!(
            a_drop
                .findings
                .iter()
                .any(|f| f.rule_id == "line/sql-destructive")
        );
        assert!(
            a_drop
                .findings
                .iter()
                .any(|f| f.rule_id == "line/sql-no-lock-timeout")
        );

        let safe_sql = make_single_file_diff(
            "migrations/003.sql",
            &[
                "SET lock_timeout = '3s';",
                "ALTER TABLE users ADD COLUMN role TEXT;",
            ],
            &[],
        );
        assert!(
            !assess_file(&safe_sql)
                .findings
                .iter()
                .any(|f| f.rule_id == "line/sql-no-lock-timeout")
        );

        let deleted_mig = make_deleted_file_diff("migrations/001.sql");
        assert!(
            assess_file(&deleted_mig)
                .findings
                .iter()
                .any(|f| f.rule_id == "status/deleted-migration")
        );
    }

    #[test]
    fn detects_sqli_cors_error_swallow_and_scripts() {
        let file = make_single_file_diff(
            "scripts/deploy.sh",
            &[
                "query = f\"SELECT * FROM users WHERE id = {uid}\"",
                "res.setHeader(\"Access-Control-Allow-Origin\", \"*\")",
                "try { run(); } catch {}",
            ],
            &[],
        );
        let a = assess_file(&file);
        for id in [
            "path/script",
            "line/sql-string-interp",
            "line/cors-wildcard",
            "line/error-swallow",
        ] {
            assert!(
                a.findings.iter().any(|f| f.rule_id == id),
                "missing rule {id}"
            );
        }

        // Case-sensitive AKIA check + Python silent except.
        let py = make_single_file_diff(
            "src/client.py",
            &["key = 'AKIAIOSFODNN7EXAMPLE'", "except Exception: pass"],
            &[],
        );
        let a_py = assess_file(&py);
        assert!(
            a_py.findings
                .iter()
                .any(|f| f.rule_id == "line/possible-secret")
        );
        assert!(
            a_py.findings
                .iter()
                .any(|f| f.rule_id == "line/error-swallow")
        );
    }

    #[test]
    fn applies_config_ignore_disable_weights_and_custom_rules() {
        let cfg = Config::parse_toml(
            r#"
ignore = ["migrations/"]
disable = ["line/removed-guard"]

[weights]
"path/config" = 5

[[rules]]
id = "custom/legacy-auth"
points = 25
summary = "touches legacy_auth flag"
path_contains = ["old_config.toml"]
"#,
        )
        .expect("valid config");

        let raw = include_str!("../tests/fixtures/sample.diff");
        let files = parse_diff(raw);
        let result = assess_diff_with_config(&files, &cfg);

        // `migrations/0001_init.sql` is ignored.
        assert_eq!(result.files.len(), 2);
        assert!(
            !result
                .files
                .iter()
                .any(|f| f.path.starts_with("migrations/"))
        );

        // `old_config.toml` (45) sorts ahead of `src/auth.rs` (40):
        // overridden `path/config` (5) + `status/deleted-config` (15) + custom (25) = 45.
        let cfg_file = &result.files[0];
        assert_eq!(cfg_file.path, "old_config.toml");
        assert_eq!(cfg_file.score, 45);
        assert!(
            cfg_file
                .findings
                .iter()
                .any(|f| f.rule_id == "custom/legacy-auth")
        );

        // `src/auth.rs` keeps `path/auth` (40) and drops `line/removed-guard` (20).
        let auth = &result.files[1];
        assert_eq!(auth.path, "src/auth.rs");
        assert_eq!(auth.score, 40);
        assert_eq!(auth.level, RiskLevel::Medium);
    }

    #[test]
    fn diffrisk_config_cannot_be_ignored_disabled_or_zero_weighted() {
        let mut cfg = Config::parse_toml(
            r#"
ignore = [".diffrisk.toml", "configs/policy.toml"]
disable = ["path/diffrisk-config", "path/config"]

[weights]
"path/diffrisk-config" = 0
"#,
        )
        .expect("valid config");
        cfg.source_path = Some("configs/policy.toml".to_string());

        let default_cfg_file =
            make_single_file_diff(".diffrisk.toml", &["ignore = [\"src/auth\"]"], &[]);
        let custom_cfg_file =
            make_single_file_diff("configs/policy.toml", &["disable = [\"path/auth\"]"], &[]);

        let result = assess_diff_with_config(&[default_cfg_file, custom_cfg_file], &cfg);
        assert_eq!(result.level, RiskLevel::High);
        assert_eq!(result.score, 60);
        assert_eq!(result.files.len(), 2);
        for file in &result.files {
            assert_eq!(file.level, RiskLevel::High);
            assert_eq!(file.score, 60);
            assert!(
                file.findings
                    .iter()
                    .any(|f| f.rule_id == "path/diffrisk-config" && f.points == 60)
            );
        }
    }

    #[test]
    fn detects_sql_rls_and_privilege_changes_outside_comments() {
        for (stmt, expected_score) in [
            (
                "CREATE FUNCTION f() RETURNS void LANGUAGE sql SECURITY DEFINER AS $$ $$;",
                70,
            ),
            // Also triggers `line/sql-no-lock-timeout` (30): 35 + 35 + 30 = 100.
            ("ALTER TABLE users DISABLE ROW LEVEL SECURITY;", 100),
            ("DROP POLICY IF EXISTS users_read ON users;", 70),
            (
                "CREATE POLICY users_read ON users FOR SELECT USING (true);",
                70,
            ),
            ("ALTER POLICY users_read ON users USING (true);", 70),
            ("GRANT ALL ON users TO authenticated;", 70),
            ("GRANT EXECUTE ON FUNCTION f() TO authenticated;", 70),
        ] {
            let sql = make_single_file_diff("migrations/004_rls.sql", &[stmt], &[]);
            let a = assess_file(&sql);
            assert_eq!(a.level, RiskLevel::High, "expected HIGH for: {stmt}");
            assert_eq!(a.score, expected_score, "unexpected score for: {stmt}");
            assert!(
                a.findings
                    .iter()
                    .any(|f| f.rule_id == "line/sql-rls-privilege"),
                "missing line/sql-rls-privilege for: {stmt}"
            );
        }

        let commented = make_single_file_diff(
            "migrations/005_comment.sql",
            &[
                "-- DROP POLICY old_policy ON users;",
                "/* DROP POLICY old ON t; */",
            ],
            &[],
        );
        assert!(
            !assess_file(&commented)
                .findings
                .iter()
                .any(|f| f.rule_id == "line/sql-rls-privilege")
        );

        for stmt in [
            "CREATE FUNCTION f() RETURNS void LANGUAGE sql SECURITY  DEFINER AS $$ $$;",
            "ALTER TABLE users NO FORCE ROW LEVEL SECURITY;",
            "ALTER ROLE app WITH BYPASSRLS;",
            "GRANT SELECT ON users TO anon;",
        ] {
            let sql = make_single_file_diff("migrations/006_rls.sql", &[stmt], &[]);
            assert!(
                assess_file(&sql)
                    .findings
                    .iter()
                    .any(|f| f.rule_id == "line/sql-rls-privilege"),
                "missing line/sql-rls-privilege for: {stmt}"
            );
        }
    }

    #[test]
    fn renamed_diffrisk_config_stays_protected_even_when_ignored() {
        let cfg = Config::parse_toml(r#"ignore = ["*.txt"]"#).expect("valid config");
        let raw = "\
diff --git a/.diffrisk.toml b/notes.txt
similarity index 100%
rename from .diffrisk.toml
rename to notes.txt
";
        let files = parse_diff(raw);
        let result = assess_diff_with_config(&files, &cfg);
        assert_eq!(result.level, RiskLevel::High);
        assert_eq!(result.score, 60);
        assert_eq!(result.files.len(), 1);
        assert!(
            result.files[0]
                .findings
                .iter()
                .any(|f| f.rule_id == "path/diffrisk-config" && f.points == 60)
        );
    }

    #[test]
    fn ignores_db_exec_but_flags_dynamic_execution() {
        let sqlite = make_single_file_diff(
            "src/store.ts",
            &[
                "this.db.exec(schema);",
                "this._db.exec('PRAGMA wal_checkpoint(TRUNCATE)');",
                "await conn.exec(sql);",
                "db_exec(q);",
                "sql_exec(q);",
                "// eval(commented)",
            ],
            &[],
        );
        assert!(
            !assess_file(&sqlite)
                .findings
                .iter()
                .any(|f| f.rule_id == "line/unsafe-exec")
        );

        for line in [
            "exec(userCmd);",
            "exec (cmd);",
            "ssh.client.exec(cmd);",
            "docker.client.exec(cmd);",
            "this.db.exec(ok); exec(bad);",
            "const fn = new  Function('return 1');",
            "eval (x);",
            "unsafe{ do_thing(); }",
        ] {
            let file = make_single_file_diff("src/runner.ts", &[line], &[]);
            assert!(
                assess_file(&file)
                    .findings
                    .iter()
                    .any(|f| f.rule_id == "line/unsafe-exec"),
                "expected line/unsafe-exec for: {line}"
            );
        }
    }

    #[test]
    fn surfaces_empty_catch_variants_at_medium_without_false_positives() {
        for line in [
            "} catch {}",
            "} catch { }",
            "} catch (err) {}",
            ".catch(() => {})",
            "catch (e: Foo<(a) => void>) {}",
            "except Exception as e: pass",
            "except ValueError: pass # ignore",
        ] {
            let file = make_single_file_diff("src/storage.ts", &[line], &[]);
            let a = assess_file(&file);
            assert_eq!(a.level, RiskLevel::Medium, "expected MED for: {line}");
            assert!(
                a.findings.iter().any(|f| f.rule_id == "line/error-swallow"),
                "missing line/error-swallow for: {line}"
            );
        }

        for line in [
            "} catch (err) { logger.warn(err); }",
            "foo(); // catch {}",
            "let s = \"catch {}\";",
            "except ValueError: log(e)",
        ] {
            let handled = make_single_file_diff("src/storage.ts", &[line], &[]);
            assert!(
                !assess_file(&handled)
                    .findings
                    .iter()
                    .any(|f| f.rule_id == "line/error-swallow"),
                "unexpected line/error-swallow for: {line}"
            );
        }
    }
}
