mod classify;
mod config;
mod diff;
mod metrics;

use classify::{RULES, assess_diff_with_config};
use config::Config;
use diff::{FileStatus, parse_diff};
use metrics::compute_metrics;

fn main() {
    let config = match Config::load_default() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    };

    // Minimal subcommand preview before we add `clap` in Step 6.
    if std::env::args().nth(1).as_deref() == Some("rules") {
        println!("Built-in rules ({}):", RULES.len());
        for rule in RULES {
            let status = if config.is_disabled(rule.id) {
                " [disabled]"
            } else {
                ""
            };
            let points = config.weight_for(rule.id, rule.points);
            println!(
                "  {:>3}  {:<26} {}{}",
                points, rule.id, rule.summary, status
            );
        }
        if !config.rules.is_empty() {
            println!("\nCustom rules ({}):", config.rules.len());
            for rule in &config.rules {
                let status = if config.is_disabled(&rule.id) {
                    " [disabled]"
                } else {
                    ""
                };
                println!(
                    "  {:>3}  {:<26} {}{}",
                    config.weight_for(&rule.id, rule.points),
                    rule.id,
                    rule.summary,
                    status
                );
            }
        }
        return;
    }

    // Step 3.5 demo: parse our sample fixture, score each file with `.diffrisk.toml`
    // if present, and explain why. Later in Step 6, main.rs reads `git diff` or stdin.
    let sample = include_str!("../tests/fixtures/sample.diff");
    let files = parse_diff(sample);
    let assessment = assess_diff_with_config(&files, &config);
    let metrics = compute_metrics(&assessment, &files);
    let blast = &metrics.blast_radius;

    println!(
        "RISK: {} (score {}/100) | {} file(s), +{}/-{} (churn {})",
        assessment.level.label(),
        assessment.score,
        blast.files_changed,
        blast.additions,
        blast.deletions,
        blast.churn
    );
    match metrics.assertions.ratio {
        Some(r) => println!(
            "ASSERTIONS: +{} / -{} vs {} prod line(s) (ratio {:.2}{})",
            metrics.assertions.test_assertions_added,
            metrics.assertions.test_assertions_removed,
            metrics.assertions.prod_lines_added,
            r,
            if metrics.assertions.needs_attention {
                ", needs review"
            } else {
                ""
            }
        ),
        None => println!("ASSERTIONS: no production lines added"),
    }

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
