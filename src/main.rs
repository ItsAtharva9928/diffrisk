mod classify;
mod config;
mod diff;
mod metrics;
mod render;

use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand, ValueEnum};

use classify::{RiskLevel, assess_diff_with_config};
use config::Config;
use diff::parse_diff;
use metrics::{compute_drift, compute_metrics};
use render::{OutputFormat, RulesFormat, render_drift, render_report, render_rules};

#[derive(Parser)]
#[command(
    name = "diffrisk",
    version,
    about = "Deterministic, zero-LLM PR risk gate and chaptered git diff reviewer"
)]
struct Cli {
    /// Optional git revision range to diff (e.g. `origin/main...HEAD`).
    rev_range: Option<String>,

    /// Read unified diff input from a file instead of git or stdin.
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,

    /// Output format for the report.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,

    /// Show matching rule IDs and point contributions.
    #[arg(long)]
    explain: bool,

    /// Fail with exit code 1 if overall diff risk exceeds this tier.
    #[arg(long, value_enum)]
    max_risk: Option<MaxRisk>,

    /// Fail with exit code 1 if changed file count exceeds N.
    #[arg(long, value_name = "N")]
    max_files: Option<usize>,

    /// Override path to `.diffrisk.toml`.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// List built-in and custom risk rules with active config overrides.
    Rules {
        /// Output format for the rule list.
        #[arg(long, value_enum, default_value_t = RulesFormat::Text)]
        format: RulesFormat,
    },
    /// Report MED/HIGH risk files touched in a post-approval git revision range.
    Drift {
        /// Git revision range to inspect (e.g. `<approved-sha>..HEAD`).
        range: String,

        /// Output format for the drift report.
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum MaxRisk {
    Low,
    Med,
    High,
}

impl From<MaxRisk> for RiskLevel {
    fn from(value: MaxRisk) -> Self {
        match value {
            MaxRisk::Low => RiskLevel::Low,
            MaxRisk::Med => RiskLevel::Medium,
            MaxRisk::High => RiskLevel::High,
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(passed) => {
            if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> Result<bool, String> {
    let mut config = match cli.config.as_deref() {
        Some(path) => Config::load_from_path(path)?,
        None => Config::load_default()?,
    };
    if let Ok(protected) = std::env::var("DIFFRISK_PROTECTED_CONFIG") {
        let trimmed = protected.trim();
        if !trimmed.is_empty() {
            config.set_source_path(trimmed);
        }
    }

    match cli.command {
        Some(Commands::Rules { format }) => {
            println!("{}", render_rules(&config, format));
            Ok(true)
        }
        Some(Commands::Drift { range, format }) => {
            let raw = run_git_diff(Some(&range))?;
            let files = parse_diff(&raw);
            let assessment = assess_diff_with_config(&files, &config);
            let report = compute_drift(&assessment);
            println!("{}", render_drift(&report, format));
            Ok(!report.has_risky_drift)
        }
        None => {
            let raw = read_diff_input(cli.file.as_deref(), cli.rev_range.as_deref())?;
            let files = parse_diff(&raw);
            let assessment = assess_diff_with_config(&files, &config);
            let metrics = compute_metrics(&assessment, &files);

            let mut budget_failures = Vec::new();
            if let Some(max_risk) = cli.max_risk {
                let limit: RiskLevel = max_risk.into();
                if assessment.level > limit {
                    budget_failures.push(format!(
                        "risk {} exceeds max-risk {}",
                        assessment.level.label(),
                        limit.label()
                    ));
                }
            }
            if let Some(max_files) = cli.max_files
                && metrics.blast_radius.exceeds_file_budget(max_files)
            {
                budget_failures.push(format!(
                    "files changed {} exceeds max-files {}",
                    metrics.blast_radius.files_changed, max_files
                ));
            }

            println!(
                "{}",
                render_report(
                    &assessment,
                    &metrics,
                    cli.format,
                    cli.explain,
                    &budget_failures
                )
            );
            Ok(budget_failures.is_empty())
        }
    }
}

fn read_diff_input(file: Option<&Path>, rev_range: Option<&str>) -> Result<String, String> {
    if let Some(path) = file {
        return fs::read_to_string(path)
            .map_err(|err| format!("failed to read {}: {err}", path.display()));
    }
    if let Some(range) = rev_range {
        return run_git_diff(Some(range));
    }
    if !io::stdin().is_terminal() {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|err| format!("failed to read stdin: {err}"))?;
        return Ok(buf);
    }
    run_git_diff(None)
}

fn run_git_diff(rev_range: Option<&str>) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("diff");
    if let Some(range) = rev_range {
        cmd.arg(range);
    }
    let output = cmd
        .output()
        .map_err(|err| format!("failed to run git diff: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        return Err(if msg.is_empty() {
            format!("git diff exited with status {}", output.status)
        } else {
            format!("git diff failed: {msg}")
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
