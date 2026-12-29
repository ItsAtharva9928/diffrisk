//! Formats risk assessments, drift reports, and rule catalogs as text, JSON, or Markdown.

use std::fmt::Write as _;

use clap::ValueEnum;
use serde::Serialize;

use crate::classify::{
    Category, DiffAssessment, FileAssessment, RULES, RiskLevel, is_lockfile, is_protected_rule,
};
use crate::config::Config;
use crate::diff::FileStatus;
use crate::metrics::{DiffMetrics, DriftReport};

/// Supported output formats for diff and drift reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
    #[value(name = "md")]
    Markdown,
}

/// Supported output formats for the `rules` subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RulesFormat {
    Text,
    Json,
}

/// Renders a full diff risk report with metrics and optional budget failures.
pub fn render_report(
    assessment: &DiffAssessment,
    metrics: &DiffMetrics,
    format: OutputFormat,
    explain: bool,
    budget_failures: &[String],
) -> String {
    match format {
        OutputFormat::Text => render_report_text(assessment, metrics, explain, budget_failures),
        OutputFormat::Json => render_report_json(assessment, metrics, budget_failures),
        OutputFormat::Markdown => {
            render_report_markdown(assessment, metrics, explain, budget_failures)
        }
    }
}

/// Renders a post-approval drift report.
pub fn render_drift(report: &DriftReport, format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => render_drift_text(report),
        OutputFormat::Json => render_drift_json(report),
        OutputFormat::Markdown => render_drift_markdown(report),
    }
}

/// Renders built-in and custom rules with active config overrides.
pub fn render_rules(config: &Config, format: RulesFormat) -> String {
    match format {
        RulesFormat::Text => render_rules_text(config),
        RulesFormat::Json => render_rules_json(config),
    }
}

fn render_report_text(
    assessment: &DiffAssessment,
    metrics: &DiffMetrics,
    explain: bool,
    budget_failures: &[String],
) -> String {
    let mut out = String::new();
    let blast = &metrics.blast_radius;

    let _ = writeln!(
        out,
        "RISK: {} (score {}/100) | {} file(s), +{}/-{} (churn {})",
        assessment.level.label(),
        assessment.score,
        blast.files_changed,
        blast.additions,
        blast.deletions,
        blast.churn
    );

    let assertions = &metrics.assertions;
    match assertions.ratio {
        Some(r) => {
            let note = if assertions.needs_attention {
                ", needs review"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "ASSERTIONS: +{} / -{} vs {} prod line(s) (ratio {:.2}{})",
                assertions.test_assertions_added,
                assertions.test_assertions_removed,
                assertions.prod_lines_added,
                r,
                note
            );
        }
        None => {
            let _ = writeln!(out, "ASSERTIONS: no production lines added");
        }
    }

    if budget_failures.is_empty() {
        let _ = writeln!(out, "BUDGET: PASS");
    } else {
        let _ = writeln!(out, "BUDGET: FAIL ({})", budget_failures.join("; "));
    }

    let (detailed, collapsed): (Vec<&FileAssessment>, Vec<&FileAssessment>) = assessment
        .files
        .iter()
        .partition(|f| f.level >= RiskLevel::Medium);

    for file in detailed {
        let _ = writeln!(
            out,
            "\n  [{:<4}] {:>3}  [{}] {} ({}, +{}/-{})",
            file.level.label(),
            file.score,
            status_tag(&file.status),
            file.path,
            file.category.label(),
            file.additions,
            file.deletions
        );
        for finding in &file.findings {
            if explain {
                let _ = writeln!(
                    out,
                    "         +{}  {} ({})",
                    finding.points, finding.reason, finding.rule_id
                );
            } else {
                let _ = writeln!(out, "         - {}", finding.reason);
            }
        }
    }

    if let Some(deps) = dependencies_summary(&collapsed) {
        let _ = writeln!(out, "\n  {deps}");
    }

    if let Some(summary) = collapsed_summary(&collapsed) {
        let _ = writeln!(out, "\n  {summary}");
    }

    out.trim_end().to_string()
}

fn render_report_markdown(
    assessment: &DiffAssessment,
    metrics: &DiffMetrics,
    explain: bool,
    budget_failures: &[String],
) -> String {
    let mut out = String::new();
    let blast = &metrics.blast_radius;
    let budget_status = if budget_failures.is_empty() {
        "PASS"
    } else {
        "FAIL"
    };
    let assertions_cell = match metrics.assertions.ratio {
        Some(r) => {
            let flag = if metrics.assertions.needs_attention {
                " (needs review)"
            } else {
                ""
            };
            format!(
                "+{} / -{} vs {} prod line(s) (ratio {:.2}){flag}",
                metrics.assertions.test_assertions_added,
                metrics.assertions.test_assertions_removed,
                metrics.assertions.prod_lines_added,
                r
            )
        }
        None => "no production lines added".to_string(),
    };

    let _ = writeln!(
        out,
        "**diffrisk:** `{}` (score **{}/100**) · Budget: **{}**\n",
        assessment.level.label(),
        assessment.score,
        budget_status
    );
    let _ = writeln!(out, "| Metric | Value |");
    let _ = writeln!(out, "| --- | --- |");
    let _ = writeln!(
        out,
        "| Files | {} ({} prod, {} test, {} docs, {} generated) |",
        blast.files_changed,
        blast.prod_files,
        blast.test_files,
        blast.doc_files,
        blast.generated_files
    );
    let _ = writeln!(
        out,
        "| Churn | +{} / -{} ({} lines) |",
        blast.additions, blast.deletions, blast.churn
    );
    let _ = writeln!(out, "| Assertions | {assertions_cell} |");
    let _ = writeln!(out, "| Budget | {budget_status} |");

    if !budget_failures.is_empty() {
        let _ = writeln!(out, "\n**Budget failures:**");
        for failure in budget_failures {
            let _ = writeln!(out, "- {failure}");
        }
    }

    let (detailed, collapsed): (Vec<&FileAssessment>, Vec<&FileAssessment>) = assessment
        .files
        .iter()
        .partition(|f| f.level >= RiskLevel::Medium);

    if !detailed.is_empty() {
        let _ = writeln!(
            out,
            "\n<details>\n<summary>HIGH / MED risk files ({})</summary>\n",
            detailed.len()
        );
        for file in detailed {
            let _ = writeln!(
                out,
                "- **`[{}]` {}** `[{}]` `{}` ({}, +{}/-{})",
                file.level.label(),
                file.score,
                status_tag(&file.status),
                file.path,
                file.category.label(),
                file.additions,
                file.deletions
            );
            for finding in &file.findings {
                if explain {
                    let _ = writeln!(
                        out,
                        "  - +{} {} (`{}`)",
                        finding.points, finding.reason, finding.rule_id
                    );
                } else {
                    let _ = writeln!(out, "  - {}", finding.reason);
                }
            }
        }
        let _ = writeln!(out, "\n</details>");
    }

    if let Some(deps) = dependencies_summary(&collapsed) {
        let _ = writeln!(out, "\n{deps}");
    }

    if let Some(summary) = collapsed_summary(&collapsed) {
        let _ = writeln!(out, "\n{summary}");
    }

    out.trim_end().to_string()
}

fn render_report_json(
    assessment: &DiffAssessment,
    metrics: &DiffMetrics,
    budget_failures: &[String],
) -> String {
    let payload = ReportJson {
        risk_level: assessment.level.label(),
        score: assessment.score,
        budget_passed: budget_failures.is_empty(),
        budget_failures,
        metrics: MetricsJson {
            blast_radius: BlastRadiusJson {
                files_changed: metrics.blast_radius.files_changed,
                prod_files: metrics.blast_radius.prod_files,
                test_files: metrics.blast_radius.test_files,
                doc_files: metrics.blast_radius.doc_files,
                generated_files: metrics.blast_radius.generated_files,
                additions: metrics.blast_radius.additions,
                deletions: metrics.blast_radius.deletions,
                churn: metrics.blast_radius.churn,
            },
            assertions: AssertionStatsJson {
                prod_lines_added: metrics.assertions.prod_lines_added,
                test_assertions_added: metrics.assertions.test_assertions_added,
                test_assertions_removed: metrics.assertions.test_assertions_removed,
                ratio: metrics.assertions.ratio,
                needs_attention: metrics.assertions.needs_attention,
            },
        },
        files: assessment
            .files
            .iter()
            .map(|f| FileJson {
                path: &f.path,
                status: status_name(&f.status),
                additions: f.additions,
                deletions: f.deletions,
                category: f.category.label(),
                risk_level: f.level.label(),
                score: f.score,
                findings: f
                    .findings
                    .iter()
                    .map(|finding| FindingJson {
                        rule_id: &finding.rule_id,
                        points: finding.points,
                        reason: &finding.reason,
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&payload).expect("report JSON serialization cannot fail")
}

fn render_drift_text(report: &DriftReport) -> String {
    if !report.has_risky_drift {
        return format!("DRIFT: CLEAN (0/{} risky file(s))", report.total_files);
    }

    let mut out = format!(
        "DRIFT: RISKY ({}/{} file(s) need re-review)",
        report.risky_files.len(),
        report.total_files
    );
    for file in &report.risky_files {
        let _ = write!(
            out,
            "\n  [{:<4}] {:>3}  {} — {}",
            file.level.label(),
            file.score,
            file.path,
            file.top_reason
        );
    }
    out
}

fn render_drift_markdown(report: &DriftReport) -> String {
    if !report.has_risky_drift {
        return format!(
            "**diffrisk drift:** `CLEAN` (0/{} risky file(s))",
            report.total_files
        );
    }

    let mut out = format!(
        "**diffrisk drift:** `RISKY` ({}/{} file(s) need re-review)\n\n| Level | Score | File | Reason |\n| --- | ---: | --- | --- |",
        report.risky_files.len(),
        report.total_files
    );
    for file in &report.risky_files {
        let _ = write!(
            out,
            "\n| `{}` | {} | `{}` | {} |",
            file.level.label(),
            file.score,
            file.path,
            file.top_reason
        );
    }
    out
}

fn render_drift_json(report: &DriftReport) -> String {
    let payload = DriftJson {
        total_files: report.total_files,
        has_risky_drift: report.has_risky_drift,
        risky_files: report
            .risky_files
            .iter()
            .map(|f| DriftFileJson {
                path: &f.path,
                risk_level: f.level.label(),
                score: f.score,
                top_reason: &f.top_reason,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&payload).expect("drift JSON serialization cannot fail")
}

fn render_rules_text(config: &Config) -> String {
    let mut out = format!("Built-in rules ({}):", RULES.len());
    for rule in RULES {
        let protected = is_protected_rule(rule.id);
        let status = if !protected && config.is_disabled(rule.id) {
            " [disabled]"
        } else {
            ""
        };
        let points = if protected {
            rule.points
        } else {
            config.weight_for(rule.id, rule.points)
        };
        let _ = write!(
            out,
            "\n  {:>3}  {:<26} {}{}",
            points, rule.id, rule.summary, status
        );
    }
    if !config.rules.is_empty() {
        let _ = write!(out, "\n\nCustom rules ({}):", config.rules.len());
        for rule in &config.rules {
            let status = if config.is_disabled(&rule.id) {
                " [disabled]"
            } else {
                ""
            };
            let _ = write!(
                out,
                "\n  {:>3}  {:<26} {}{}",
                config.weight_for(&rule.id, rule.points),
                rule.id,
                rule.summary,
                status
            );
        }
    }
    out
}

fn render_rules_json(config: &Config) -> String {
    let mut rules: Vec<RuleJson<'_>> = RULES
        .iter()
        .map(|rule| {
            let protected = is_protected_rule(rule.id);
            RuleJson {
                id: rule.id,
                points: if protected {
                    rule.points
                } else {
                    config.weight_for(rule.id, rule.points)
                },
                default_points: rule.points,
                summary: rule.summary,
                disabled: !protected && config.is_disabled(rule.id),
                custom: false,
            }
        })
        .collect();
    for rule in &config.rules {
        rules.push(RuleJson {
            id: &rule.id,
            points: config.weight_for(&rule.id, rule.points),
            default_points: rule.points,
            summary: &rule.summary,
            disabled: config.is_disabled(&rule.id),
            custom: true,
        });
    }
    serde_json::to_string_pretty(&RulesJson { rules })
        .expect("rules JSON serialization cannot fail")
}

/// Churn threshold at which a collapsed lockfile gets an explicit callout.
const LARGE_LOCKFILE_CHURN: usize = 500;
const MAX_LISTED_DEP_FILES: usize = 8;

/// Surfaces manifest and lockfile changes explicitly instead of hiding them
/// inside `LOW/other` collapsed counts.
fn dependencies_summary(collapsed: &[&FileAssessment]) -> Option<String> {
    let deps: Vec<&FileAssessment> = collapsed
        .iter()
        .copied()
        .filter(|f| f.category == Category::Dependencies)
        .collect();
    if deps.is_empty() {
        return None;
    }

    let (large_locks, other_deps): (Vec<&FileAssessment>, Vec<&FileAssessment>) =
        deps.iter().copied().partition(|file| {
            is_lockfile(&file.path.to_ascii_lowercase())
                && file.additions + file.deletions >= LARGE_LOCKFILE_CHURN
        });

    let large_count = large_locks.len();
    let other_budget = MAX_LISTED_DEP_FILES.saturating_sub(large_count);
    let shown_count = large_count + other_deps.len().min(other_budget);

    let mut items: Vec<String> = large_locks
        .into_iter()
        .map(|file| {
            format!(
                "{} [large lockfile] +{}/-{}",
                file.path, file.additions, file.deletions
            )
        })
        .chain(
            other_deps
                .into_iter()
                .take(other_budget)
                .map(|file| format!("{} +{}/-{}", file.path, file.additions, file.deletions)),
        )
        .collect();
    if deps.len() > shown_count {
        items.push(format!("+{} more", deps.len() - shown_count));
    }

    Some(format!(
        "DEPENDENCIES: {} file(s) ({})",
        deps.len(),
        items.join(", ")
    ))
}

/// Builds a single compact summary line for non-dependency `LOW` / `Docs` / `Generated` files.
fn collapsed_summary(collapsed: &[&FileAssessment]) -> Option<String> {
    let remaining: Vec<&&FileAssessment> = collapsed
        .iter()
        .filter(|f| f.category != Category::Dependencies)
        .collect();
    if remaining.is_empty() {
        return None;
    }

    let mut low = 0usize;
    let mut docs = 0usize;
    let mut generated = 0usize;
    let mut additions = 0usize;
    let mut deletions = 0usize;

    for file in &remaining {
        additions += file.additions;
        deletions += file.deletions;
        match file.category {
            Category::Docs => docs += 1,
            Category::Generated => generated += 1,
            _ => low += 1,
        }
    }

    let mut parts = Vec::new();
    if low > 0 {
        parts.push(format!("{low} low"));
    }
    if docs > 0 {
        parts.push(format!("{docs} docs"));
    }
    if generated > 0 {
        parts.push(format!("{generated} generated"));
    }

    Some(format!(
        "LOW/other: {} file(s) collapsed ({}) — +{}/-{}",
        remaining.len(),
        parts.join(", "),
        additions,
        deletions
    ))
}

fn status_tag(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "ADD",
        FileStatus::Modified => "MOD",
        FileStatus::Deleted => "DEL",
        FileStatus::Renamed => "REN",
    }
}

fn status_name(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "added",
        FileStatus::Modified => "modified",
        FileStatus::Deleted => "deleted",
        FileStatus::Renamed => "renamed",
    }
}

#[derive(Serialize)]
struct ReportJson<'a> {
    risk_level: &'static str,
    score: u16,
    budget_passed: bool,
    budget_failures: &'a [String],
    metrics: MetricsJson,
    files: Vec<FileJson<'a>>,
}

#[derive(Serialize)]
struct MetricsJson {
    blast_radius: BlastRadiusJson,
    assertions: AssertionStatsJson,
}

#[derive(Serialize)]
struct BlastRadiusJson {
    files_changed: usize,
    prod_files: usize,
    test_files: usize,
    doc_files: usize,
    generated_files: usize,
    additions: usize,
    deletions: usize,
    churn: usize,
}

#[derive(Serialize)]
struct AssertionStatsJson {
    prod_lines_added: usize,
    test_assertions_added: usize,
    test_assertions_removed: usize,
    ratio: Option<f64>,
    needs_attention: bool,
}

#[derive(Serialize)]
struct FileJson<'a> {
    path: &'a str,
    status: &'static str,
    additions: usize,
    deletions: usize,
    category: &'static str,
    risk_level: &'static str,
    score: u16,
    findings: Vec<FindingJson<'a>>,
}

#[derive(Serialize)]
struct FindingJson<'a> {
    rule_id: &'a str,
    points: u16,
    reason: &'a str,
}

#[derive(Serialize)]
struct DriftJson<'a> {
    total_files: usize,
    has_risky_drift: bool,
    risky_files: Vec<DriftFileJson<'a>>,
}

#[derive(Serialize)]
struct DriftFileJson<'a> {
    path: &'a str,
    risk_level: &'static str,
    score: u16,
    top_reason: &'a str,
}

#[derive(Serialize)]
struct RulesJson<'a> {
    rules: Vec<RuleJson<'a>>,
}

#[derive(Serialize)]
struct RuleJson<'a> {
    id: &'a str,
    points: u16,
    default_points: u16,
    summary: &'a str,
    disabled: bool,
    custom: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::assess_diff;
    use crate::diff::parse_diff;
    use crate::metrics::{compute_drift, compute_metrics};

    fn mixed_diff() -> &'static str {
        "\
diff --git a/src/auth.rs b/src/auth.rs
--- a/src/auth.rs
+++ b/src/auth.rs
@@ -1 +1 @@
-    user.is_verified && user.has_active_session()
+    user.has_active_session()
diff --git a/src/util.rs b/src/util.rs
--- a/src/util.rs
+++ b/src/util.rs
@@ -0,0 +1 @@
+pub fn answer() -> u8 { 42 }
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -0,0 +1 @@
+docs update
diff --git a/dist/bundle.min.js b/dist/bundle.min.js
--- a/dist/bundle.min.js
+++ b/dist/bundle.min.js
@@ -0,0 +1 @@
+console.log(1);
"
    }

    #[test]
    fn text_report_collapses_low_files_and_toggles_explain() {
        let files = parse_diff(mixed_diff());
        let assessment = assess_diff(&files);
        let metrics = compute_metrics(&assessment, &files);

        let plain = render_report(&assessment, &metrics, OutputFormat::Text, false, &[]);
        assert!(plain.contains("RISK: HIGH"));
        assert!(plain.contains("BUDGET: PASS"));
        assert!(plain.contains("src/auth.rs"));
        assert!(!plain.contains("src/util.rs"));
        assert!(!plain.contains("README.md"));
        assert!(!plain.contains("bundle.min.js"));
        assert!(plain.contains("3 file(s) collapsed (1 low, 1 docs, 1 generated)"));
        assert!(!plain.contains("path/auth"));
        assert!(!plain.contains("+40"));

        let explained = render_report(
            &assessment,
            &metrics,
            OutputFormat::Text,
            true,
            &["risk HIGH exceeds max-risk MED".to_string()],
        );
        assert!(explained.contains("BUDGET: FAIL (risk HIGH exceeds max-risk MED)"));
        assert!(explained.contains("+40"));
        assert!(explained.contains("(path/auth)"));
    }

    #[test]
    fn json_report_contains_expected_schema_keys() {
        let files = parse_diff(mixed_diff());
        let assessment = assess_diff(&files);
        let metrics = compute_metrics(&assessment, &files);
        let failures = vec!["files changed 4 exceeds max-files 2".to_string()];

        let raw = render_report(&assessment, &metrics, OutputFormat::Json, false, &failures);
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON");
        assert_eq!(parsed["risk_level"], "HIGH");
        assert_eq!(parsed["score"], 60);
        assert_eq!(parsed["budget_passed"], false);
        assert_eq!(parsed["budget_failures"].as_array().unwrap().len(), 1);
        assert_eq!(parsed["metrics"]["blast_radius"]["files_changed"], 4);
        assert!(parsed["metrics"]["assertions"].is_object());
        let json_files = parsed["files"].as_array().unwrap();
        assert_eq!(json_files.len(), 4);
        assert!(!json_files[0]["findings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn markdown_report_uses_table_and_details() {
        let files = parse_diff(mixed_diff());
        let assessment = assess_diff(&files);
        let metrics = compute_metrics(&assessment, &files);

        let md = render_report(&assessment, &metrics, OutputFormat::Markdown, true, &[]);
        assert!(md.contains("**diffrisk:** `HIGH`"));
        assert!(md.contains("| Metric | Value |"));
        assert!(md.contains("<details>"));
        assert!(md.contains("</details>"));
        assert!(md.contains("`path/auth`"));
        assert!(md.contains("LOW/other: 3 file(s) collapsed"));
    }

    #[test]
    fn drift_renders_all_formats() {
        let files = parse_diff(mixed_diff());
        let assessment = assess_diff(&files);
        let drift = compute_drift(&assessment);

        let text = render_drift(&drift, OutputFormat::Text);
        assert!(text.contains("DRIFT: RISKY (1/4 file(s) need re-review)"));
        assert!(text.contains("src/auth.rs"));

        let md = render_drift(&drift, OutputFormat::Markdown);
        assert!(md.contains("**diffrisk drift:** `RISKY`"));
        assert!(md.contains("| `HIGH` | 60 | `src/auth.rs` |"));

        let raw_json = render_drift(&drift, OutputFormat::Json);
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).expect("valid JSON");
        assert_eq!(parsed["total_files"], 4);
        assert_eq!(parsed["has_risky_drift"], true);
        assert_eq!(parsed["risky_files"][0]["path"], "src/auth.rs");

        let clean = compute_drift(&assess_diff(&parse_diff(
            "diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -0,0 +1 @@\n+hi\n",
        )));
        assert!(render_drift(&clean, OutputFormat::Text).contains("DRIFT: CLEAN"));
    }

    #[test]
    fn surfaces_manifest_and_large_lockfile_instead_of_collapsing() {
        let mut raw = String::from(
            "\
diff --git a/package.json b/package.json
--- a/package.json
+++ b/package.json
@@ -1 +1 @@
-\"a\": \"1\"
+\"a\": \"2\"
diff --git a/src/util.rs b/src/util.rs
--- a/src/util.rs
+++ b/src/util.rs
@@ -0,0 +1 @@
+pub fn ok() {}
diff --git a/pnpm-lock.yaml b/pnpm-lock.yaml
--- a/pnpm-lock.yaml
+++ b/pnpm-lock.yaml
@@ -0,0 +1,500 @@
",
        );
        for i in 0..500 {
            raw.push_str(&format!("+pkg-{i}: 1.0.0\n"));
        }

        let files = parse_diff(&raw);
        let assessment = assess_diff(&files);
        let metrics = compute_metrics(&assessment, &files);

        for fmt in [OutputFormat::Text, OutputFormat::Markdown] {
            let out = render_report(&assessment, &metrics, fmt, false, &[]);
            assert!(out.contains("DEPENDENCIES: 2 file(s)"));
            assert!(out.contains("package.json +1/-1"));
            assert!(out.contains("pnpm-lock.yaml [large lockfile] +500/-0"));
            assert!(out.contains("LOW/other: 1 file(s) collapsed (1 low)"));
        }
    }

    #[test]
    fn large_lockfile_stays_visible_when_rule_disabled_and_over_cap() {
        let mut raw = String::new();
        for i in 0..9 {
            raw.push_str(&format!(
                "diff --git a/pkg-{i}/package.json b/pkg-{i}/package.json\n--- a/pkg-{i}/package.json\n+++ b/pkg-{i}/package.json\n@@ -1 +1 @@\n-\"a\":\"1\"\n+\"a\":\"2\"\n"
            ));
        }
        raw.push_str(
            "diff --git a/Cargo.lock b/Cargo.lock\n--- a/Cargo.lock\n+++ b/Cargo.lock\n@@ -0,0 +1,500 @@\n",
        );
        for i in 0..500 {
            raw.push_str(&format!("+pkg-{i}\n"));
        }

        let cfg = Config::parse_toml(r#"disable = ["path/lockfile"]"#).expect("valid config");
        let files = parse_diff(&raw);
        let assessment = crate::classify::assess_diff_with_config(&files, &cfg);
        let metrics = compute_metrics(&assessment, &files);
        let out = render_report(&assessment, &metrics, OutputFormat::Text, false, &[]);
        assert!(out.contains("DEPENDENCIES: 10 file(s)"));
        assert!(out.contains("Cargo.lock [large lockfile] +500/-0"));
        assert!(out.contains("+2 more"));
    }

    #[test]
    fn render_rules_shows_protected_rule_active_at_default_weight() {
        let cfg = Config::parse_toml(
            r#"
disable = ["path/diffrisk-config"]

[weights]
"path/diffrisk-config" = 0
"#,
        )
        .expect("valid config");

        let text = render_rules(&cfg, RulesFormat::Text);
        let protected_line = text
            .lines()
            .find(|l| l.contains("path/diffrisk-config"))
            .expect("protected rule present");
        assert!(protected_line.trim_start().starts_with("60 "));
        assert!(!protected_line.contains("[disabled]"));

        let json: serde_json::Value =
            serde_json::from_str(&render_rules(&cfg, RulesFormat::Json)).expect("valid JSON");
        let entry = json["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "path/diffrisk-config")
            .expect("protected rule in JSON");
        assert_eq!(entry["points"], 60);
        assert_eq!(entry["disabled"], false);
    }
}
