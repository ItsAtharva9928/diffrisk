mod classify;
mod diff;

use classify::assess_diff;
use diff::{FileStatus, parse_diff};

fn main() {
    // Step 3 demo: parse our sample fixture, score each file, and explain why.
    // Later in Step 6, main.rs will read `git diff` or stdin with CLI flags.
    let sample = include_str!("../tests/fixtures/sample.diff");
    let files = parse_diff(sample);
    let assessment = assess_diff(&files);

    println!(
        "RISK: {} (score {}/100) | {} file(s)",
        assessment.level.label(),
        assessment.score,
        assessment.files.len()
    );

    for file in assessment.files {
        let tag = match file.status {
            FileStatus::Added => "ADD",
            FileStatus::Modified => "MOD",
            FileStatus::Deleted => "DEL",
            FileStatus::Renamed => "REN",
        };
        println!(
            "\n  [{:<4}] {:>3}  [{tag}] {} ({}, +{}/-{})",
            file.level.label(),
            file.score,
            file.path,
            file.category.label(),
            file.additions,
            file.deletions
        );
        for finding in file.findings {
            println!(
                "         +{}  {} ({})",
                finding.points, finding.reason, finding.rule_id
            );
        }
    }
}
