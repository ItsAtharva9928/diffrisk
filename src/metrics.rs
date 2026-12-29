//! Quantitative diff signals: blast radius, assertion density, and post-approval drift.

use std::collections::HashSet;

use crate::classify::{Category, DiffAssessment, RiskLevel};
use crate::diff::{DiffLine, FileDiff};

/// Minimum added non-test/non-doc lines before assertion-ratio warnings fire.
pub const UNTESTED_LINE_THRESHOLD: usize = 20;

/// Minimum `test_assertions_added / prod_lines_added` ratio once
/// `prod_lines_added >= UNTESTED_LINE_THRESHOLD` (1 assertion per 20 prod lines).
pub const MIN_ASSERTION_RATIO: f64 = 0.05;

/// Aggregate size and file-mix stats for a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlastRadius {
    pub files_changed: usize,
    pub prod_files: usize,
    pub test_files: usize,
    pub doc_files: usize,
    pub generated_files: usize,
    pub additions: usize,
    pub deletions: usize,
    pub churn: usize,
}

impl BlastRadius {
    pub fn exceeds_file_budget(&self, max_files: usize) -> bool {
        self.files_changed > max_files
    }
}

/// Tracks whether tests grew alongside production code changes.
#[derive(Debug, Clone, PartialEq)]
pub struct AssertionStats {
    pub prod_lines_added: usize,
    pub test_assertions_added: usize,
    pub test_assertions_removed: usize,
    /// `test_assertions_added / prod_lines_added`, or `None` if no prod lines were added.
    pub ratio: Option<f64>,
    /// True when production code grew by at least `UNTESTED_LINE_THRESHOLD` lines
    /// with assertion ratio below `MIN_ASSERTION_RATIO`, or when net assertions
    /// dropped while prod code was added.
    pub needs_attention: bool,
}

/// Summary of risky files touched *after* a commit/PR was approved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftReport {
    pub total_files: usize,
    pub risky_files: Vec<DriftFile>,
    pub has_risky_drift: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftFile {
    pub path: String,
    pub level: RiskLevel,
    pub score: u16,
    pub top_reason: String,
}

/// Combined metrics computed from a parsed diff and its risk assessment.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffMetrics {
    pub blast_radius: BlastRadius,
    pub assertions: AssertionStats,
}

/// Computes blast radius and assertion-density signals for non-ignored files.
pub fn compute_metrics(assessment: &DiffAssessment, files: &[FileDiff]) -> DiffMetrics {
    let mut blast = BlastRadius {
        files_changed: assessment.files.len(),
        prod_files: 0,
        test_files: 0,
        doc_files: 0,
        generated_files: 0,
        additions: 0,
        deletions: 0,
        churn: 0,
    };

    let mut test_paths: HashSet<&str> = HashSet::new();
    let mut prod_paths: HashSet<&str> = HashSet::new();

    for file in &assessment.files {
        blast.additions += file.additions;
        blast.deletions += file.deletions;
        match file.category {
            Category::Tests => {
                blast.test_files += 1;
                test_paths.insert(file.path.as_str());
            }
            Category::Docs => blast.doc_files += 1,
            Category::Generated => blast.generated_files += 1,
            _ => {
                blast.prod_files += 1;
                prod_paths.insert(file.path.as_str());
            }
        }
    }
    blast.churn = blast.additions + blast.deletions;

    let mut prod_lines_added = 0;
    let mut test_assertions_added = 0;
    let mut test_assertions_removed = 0;

    for file in files {
        if prod_paths.contains(file.path.as_str()) {
            prod_lines_added += file.additions();
        } else if test_paths.contains(file.path.as_str()) {
            for hunk in &file.hunks {
                for line in &hunk.lines {
                    match line {
                        DiffLine::Added(text) if is_assertion_line(text) => {
                            test_assertions_added += 1;
                        }
                        DiffLine::Removed(text) if is_assertion_line(text) => {
                            test_assertions_removed += 1;
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let ratio = if prod_lines_added > 0 {
        Some(test_assertions_added as f64 / prod_lines_added as f64)
    } else {
        None
    };

    let net_assertions_dropped =
        prod_lines_added > 0 && test_assertions_removed > test_assertions_added;
    let low_assertion_ratio = prod_lines_added >= UNTESTED_LINE_THRESHOLD
        && ratio.is_some_and(|r| r < MIN_ASSERTION_RATIO);

    DiffMetrics {
        blast_radius: blast,
        assertions: AssertionStats {
            prod_lines_added,
            test_assertions_added,
            test_assertions_removed,
            ratio,
            needs_attention: net_assertions_dropped || low_assertion_ratio,
        },
    }
}

/// Filters a post-approval diff assessment (`<approved-sha>..HEAD`) down to
/// `MED`/`HIGH` files that merit re-review.
pub fn compute_drift(assessment: &DiffAssessment) -> DriftReport {
    let risky_files: Vec<DriftFile> = assessment
        .files
        .iter()
        .filter(|f| f.level >= RiskLevel::Medium)
        .map(|f| DriftFile {
            path: f.path.clone(),
            level: f.level,
            score: f.score,
            top_reason: f
                .findings
                .first()
                .map(|finding| finding.reason.clone())
                .unwrap_or_else(|| "risk threshold reached".to_string()),
        })
        .collect();

    let has_risky_drift = !risky_files.is_empty();
    DriftReport {
        total_files: assessment.files.len(),
        risky_files,
        has_risky_drift,
    }
}

/// Detects common test assertion lines across Rust, JS/TS, Python, and Go.
fn is_assertion_line(line: &str) -> bool {
    let lower = line.trim_start().to_ascii_lowercase();
    if lower.starts_with("//") || lower.starts_with('#') {
        return false;
    }
    const MARKERS: &[&str] = &[
        "assert!",
        "assert_eq!",
        "assert_ne!",
        "debug_assert",
        "expect(",
        "assert(",
        "assert.",
        "assert ",
        "self.assert",
        "pytest.raises",
        "t.error",
        "t.fatal",
        "require.",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::{assess_diff, assess_diff_with_config};
    use crate::config::Config;
    use crate::diff::parse_diff;

    #[test]
    fn computes_blast_radius_and_respects_ignored_files() {
        let raw = include_str!("../tests/fixtures/sample.diff");
        let files = parse_diff(raw);
        let cfg = Config::parse_toml(r#"ignore = ["migrations/"]"#).expect("valid config");
        let assessment = assess_diff_with_config(&files, &cfg);

        let metrics = compute_metrics(&assessment, &files);
        assert_eq!(metrics.blast_radius.files_changed, 2);
        assert_eq!(metrics.blast_radius.prod_files, 2);
        assert_eq!(metrics.blast_radius.additions, 1);
        assert_eq!(metrics.blast_radius.deletions, 3);
        assert_eq!(metrics.blast_radius.churn, 4);
        assert!(metrics.blast_radius.exceeds_file_budget(1));
        assert!(!metrics.blast_radius.exceeds_file_budget(2));
        // Only 1 prod line added (`src/auth.rs`), below threshold of 20.
        assert_eq!(metrics.assertions.prod_lines_added, 1);
        assert!(!metrics.assertions.needs_attention);
    }

    #[test]
    fn detects_assertions_across_ts_py_go_rust() {
        let raw = "\
diff --git a/src/app.rs b/src/app.rs
--- a/src/app.rs
+++ b/src/app.rs
@@ -1 +1,2 @@
+let a = 1;
+let b = 2;
diff --git a/tests/all_test.rs b/tests/all_test.rs
--- a/tests/all_test.rs
+++ b/tests/all_test.rs
@@ -1 +1,5 @@
+assert_eq!(a, 1);
+expect(b).toBe(2);
+assert ok
+t.Fatalf(\"boom\")
+// assert_eq!(ignored_comment, true);
";
        let files = parse_diff(raw);
        let assessment = assess_diff(&files);
        let metrics = compute_metrics(&assessment, &files);

        assert_eq!(metrics.blast_radius.prod_files, 1);
        assert_eq!(metrics.blast_radius.test_files, 1);
        assert_eq!(metrics.assertions.prod_lines_added, 2);
        assert_eq!(metrics.assertions.test_assertions_added, 4);
        assert_eq!(metrics.assertions.ratio, Some(2.0));
        assert!(!metrics.assertions.needs_attention);
    }

    #[test]
    fn flags_large_untested_change_and_handles_zero_prod_lines() {
        let mut prod_body = String::from(
            "diff --git a/src/service.rs b/src/service.rs\n--- a/src/service.rs\n+++ b/src/service.rs\n@@ -0,0 +1,20 @@\n",
        );
        for i in 0..20 {
            prod_body.push_str(&format!("+let line_{i} = {i};\n"));
        }
        let prod_files = parse_diff(&prod_body);
        let prod_metrics = compute_metrics(&assess_diff(&prod_files), &prod_files);
        assert_eq!(prod_metrics.assertions.prod_lines_added, 20);
        assert_eq!(prod_metrics.assertions.ratio, Some(0.0));
        assert!(prod_metrics.assertions.needs_attention);

        let doc_files = parse_diff(
            "diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -0,0 +1 @@\n+hello\n",
        );
        let doc_metrics = compute_metrics(&assess_diff(&doc_files), &doc_files);
        assert_eq!(doc_metrics.assertions.ratio, None);
        assert!(!doc_metrics.assertions.needs_attention);
    }

    #[test]
    fn flags_very_low_assertion_ratio_but_allows_healthy_ratio() {
        let mut low_ratio = String::from(
            "diff --git a/src/service.rs b/src/service.rs\n--- a/src/service.rs\n+++ b/src/service.rs\n@@ -0,0 +1,100 @@\n",
        );
        for i in 0..100 {
            low_ratio.push_str(&format!("+let line_{i} = {i};\n"));
        }
        low_ratio.push_str(
            "diff --git a/tests/service_test.rs b/tests/service_test.rs\n--- a/tests/service_test.rs\n+++ b/tests/service_test.rs\n@@ -0,0 +1,1 @@\n+assert_eq!(1, 1);\n",
        );
        let low_files = parse_diff(&low_ratio);
        let low_metrics = compute_metrics(&assess_diff(&low_files), &low_files);
        assert_eq!(low_metrics.assertions.ratio, Some(0.01));
        assert!(low_metrics.assertions.needs_attention);

        let mut ok_ratio = String::from(
            "diff --git a/src/service.rs b/src/service.rs\n--- a/src/service.rs\n+++ b/src/service.rs\n@@ -0,0 +1,20 @@\n",
        );
        for i in 0..20 {
            ok_ratio.push_str(&format!("+let line_{i} = {i};\n"));
        }
        ok_ratio.push_str(
            "diff --git a/tests/service_test.rs b/tests/service_test.rs\n--- a/tests/service_test.rs\n+++ b/tests/service_test.rs\n@@ -0,0 +1,1 @@\n+assert_eq!(1, 1);\n",
        );
        let ok_files = parse_diff(&ok_ratio);
        let ok_metrics = compute_metrics(&assess_diff(&ok_files), &ok_files);
        assert_eq!(ok_metrics.assertions.ratio, Some(0.05));
        assert!(!ok_metrics.assertions.needs_attention);
    }

    #[test]
    fn drift_report_keeps_only_medium_and_high_files() {
        let raw = "\
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -0,0 +1 @@
+typo fix
diff --git a/src/auth.rs b/src/auth.rs
--- a/src/auth.rs
+++ b/src/auth.rs
@@ -1 +1 @@
-if ok && valid {}
+ok
";
        let files = parse_diff(raw);
        let assessment = assess_diff(&files);
        let drift = compute_drift(&assessment);

        assert_eq!(drift.total_files, 2);
        assert!(drift.has_risky_drift);
        assert_eq!(drift.risky_files.len(), 1);
        assert_eq!(drift.risky_files[0].path, "src/auth.rs");
        assert_eq!(drift.risky_files[0].level, RiskLevel::High);
    }
}
