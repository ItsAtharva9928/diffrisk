//! Deterministic risk rules and scoring for parsed `FileDiff` entries.

use crate::diff::{DiffLine, FileDiff, FileStatus};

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
    pub rule_id: &'static str,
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

/// Assesses every file in a diff and sorts results deterministically:
/// highest risk tier -> highest score -> alphabetical path.
pub fn assess_diff(files: &[FileDiff]) -> DiffAssessment {
    let mut assessed: Vec<FileAssessment> = files.iter().map(assess_file).collect();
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

/// Scores a single `FileDiff` using starter path and line-content rules.
pub fn assess_file(file: &FileDiff) -> FileAssessment {
    let path_lower = file.path.to_ascii_lowercase();
    let mut findings: Vec<Finding> = Vec::new();

    let (category, skip_code_rules) = classify_path(&path_lower, &mut findings);

    if !skip_code_rules {
        apply_status_rules(file, category, &mut findings);
        apply_line_rules(file, &path_lower, category, &mut findings);
    }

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

/// Assigns a review category from the path and emits path-level risk findings.
/// Returns `(category, skip_code_rules)`.
fn classify_path(path: &str, findings: &mut Vec<Finding>) -> (Category, bool) {
    if is_generated(path) {
        return (Category::Generated, true);
    }

    if is_lockfile(path) {
        push_finding(findings, "path/lockfile", 20, "dependency lockfile changed");
        return (Category::Dependencies, true);
    }

    if is_doc_file(path) {
        return (Category::Docs, true);
    }

    if is_test_file(path) {
        return (Category::Tests, true);
    }

    if is_ci_file(path) {
        push_finding(
            findings,
            "path/ci",
            35,
            "CI workflow or container definition changed",
        );
        return (Category::CiWorkflow, false);
    }

    if is_migration_file(path) {
        push_finding(
            findings,
            "path/migration",
            35,
            "database schema or migration changed",
        );
        return (Category::SchemaMigrations, false);
    }

    if is_auth_path(path) {
        push_finding(
            findings,
            "path/auth",
            40,
            "auth, crypto, or access-control path changed",
        );
        return (Category::AuthSecurity, false);
    }

    if is_dep_manifest(path) {
        push_finding(findings, "path/manifest", 20, "dependency manifest changed");
        return (Category::Dependencies, false);
    }

    if is_config_file(path) {
        push_finding(
            findings,
            "path/config",
            30,
            "runtime config, env, or infra file changed",
        );
        return (Category::ConfigEnv, false);
    }

    (Category::Logic, false)
}

fn apply_status_rules(file: &FileDiff, category: Category, findings: &mut Vec<Finding>) {
    if file.status == FileStatus::Deleted {
        match category {
            Category::ConfigEnv => push_finding(
                findings,
                "status/deleted-config",
                15,
                "config or env file was deleted",
            ),
            Category::AuthSecurity => push_finding(
                findings,
                "status/deleted-auth",
                25,
                "auth or security file was deleted",
            ),
            _ => {}
        }
    }
}

fn apply_line_rules(
    file: &FileDiff,
    path_lower: &str,
    category: Category,
    findings: &mut Vec<Finding>,
) {
    let mut added_lines = Vec::new();
    let mut removed_lines = Vec::new();

    for hunk in &file.hunks {
        for line in &hunk.lines {
            match line {
                DiffLine::Added(text) => added_lines.push(text.to_ascii_lowercase()),
                DiffLine::Removed(text) => removed_lines.push(text.to_ascii_lowercase()),
                DiffLine::Context(_) => {}
            }
        }
    }

    // Rule: potential hardcoded secret tokens added to the diff.
    if added_lines.iter().any(|l| looks_like_secret(l)) {
        push_finding(
            findings,
            "line/possible-secret",
            45,
            "added line matches a hardcoded secret or private-key pattern",
        );
    }

    // Rule: unsafe/dynamic execution sinks.
    let exec_sinks = [
        "eval(",
        "exec(",
        "child_process",
        "os.system(",
        "shell=true",
        "unsafe {",
    ];
    if added_lines
        .iter()
        .any(|l| exec_sinks.iter().any(|pat| l.contains(pat)))
    {
        push_finding(
            findings,
            "line/unsafe-exec",
            35,
            "added dynamic execution or `unsafe` block",
        );
    }

    // Rule: explicit TLS/auth verification bypass flags.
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
        .any(|l| bypass_flags.iter().any(|pat| l.contains(pat)))
    {
        push_finding(
            findings,
            "line/security-bypass",
            40,
            "added flag disables TLS or auth verification",
        );
    }

    // Rule: GitHub Actions `pull_request_target` risk.
    if category == Category::CiWorkflow
        && added_lines
            .iter()
            .any(|l| l.contains("pull_request_target"))
    {
        push_finding(
            findings,
            "line/ci-pr-target",
            40,
            "uses `pull_request_target` trigger (secret-exposure risk)",
        );
    }

    // Rule: SQL DDL / destructive operations.
    if path_lower.ends_with(".sql") || category == Category::SchemaMigrations {
        let has_ddl = added_lines.iter().any(|l| {
            l.contains("alter table")
                || l.contains("drop table")
                || l.contains("drop column")
                || l.contains("truncate ")
        });
        let sets_lock_timeout = added_lines.iter().any(|l| l.contains("lock_timeout"));

        if has_ddl && !sets_lock_timeout {
            push_finding(
                findings,
                "line/sql-no-lock-timeout",
                30,
                "SQL DDL added without `lock_timeout` (lock-queue risk)",
            );
        }
    }

    // Rule: removed boolean guard without an equivalent added guard.
    let removed_guards = removed_lines.iter().filter(|l| has_guard_token(l)).count();
    let added_guards = added_lines.iter().filter(|l| has_guard_token(l)).count();
    if removed_guards > added_guards {
        push_finding(
            findings,
            "line/removed-guard",
            20,
            format!(
                "removed more guard checks than added ({removed_guards} removed vs {added_guards} added)"
            ),
        );
    }
}

fn push_finding(
    findings: &mut Vec<Finding>,
    rule_id: &'static str,
    points: u16,
    reason: impl Into<String>,
) {
    findings.push(Finding {
        rule_id,
        points,
        reason: reason.into(),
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

fn is_generated(path: &str) -> bool {
    path.contains("/dist/")
        || path.contains("/generated/")
        || path.ends_with(".min.js")
        || path.ends_with(".min.css")
        || path.ends_with(".pb.go")
        || path.ends_with("_pb2.py")
        || path.ends_with(".snap")
}

fn is_lockfile(path: &str) -> bool {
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

fn looks_like_secret(line: &str) -> bool {
    line.contains("begin private key")
        || line.contains("aws_secret_access_key")
        || line.contains("ghp_")
        || line.contains("sk-proj-")
        || line.contains("sk-ant-")
        || line.contains("akia")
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
        let author = make_single_file_diff("src/author.rs", &["let name = \"ada\";"], &[]);
        let test = make_single_file_diff("tests/auth_test.rs", &["let ok = true;"], &[]);

        for file in [doc, author, test] {
            let a = assess_file(&file);
            assert_eq!(a.level, RiskLevel::Low, "unexpected risk for {}", a.path);
            assert_eq!(a.score, 0);
        }
    }

    #[test]
    fn detects_ci_secret_and_caps_score_at_100() {
        let file = make_single_file_diff(
            ".github/workflows/ci.yml",
            &["on: pull_request_target", "TOKEN: ghp_exampletoken123456"],
            &[],
        );
        let a = assess_file(&file);
        assert_eq!(a.category, Category::CiWorkflow);
        assert_eq!(a.level, RiskLevel::High);
        assert_eq!(a.score, 100);
        assert!(a.findings.iter().any(|f| f.rule_id == "line/ci-pr-target"));
        assert!(
            a.findings
                .iter()
                .any(|f| f.rule_id == "line/possible-secret")
        );
    }

    #[test]
    fn flags_sql_ddl_only_without_lock_timeout() {
        let unsafe_sql = make_single_file_diff(
            "migrations/002.sql",
            &["ALTER TABLE users ADD COLUMN role TEXT;"],
            &[],
        );
        let safe_sql = make_single_file_diff(
            "migrations/003.sql",
            &[
                "SET lock_timeout = '3s';",
                "ALTER TABLE users ADD COLUMN role TEXT;",
            ],
            &[],
        );

        let a_unsafe = assess_file(&unsafe_sql);
        let a_safe = assess_file(&safe_sql);

        assert!(
            a_unsafe
                .findings
                .iter()
                .any(|f| f.rule_id == "line/sql-no-lock-timeout")
        );
        assert!(
            !a_safe
                .findings
                .iter()
                .any(|f| f.rule_id == "line/sql-no-lock-timeout")
        );
    }
}
