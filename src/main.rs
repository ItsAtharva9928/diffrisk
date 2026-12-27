mod diff;

use diff::{FileStatus, parse_diff};

fn main() {
    // Step 2 demo: parse our sample fixture and print a compact summary.
    // Later in Step 6, main.rs will read `git diff` or stdin with CLI flags.
    let sample = include_str!("../tests/fixtures/sample.diff");
    let files = parse_diff(sample);

    println!("Parsed {} file(s):", files.len());
    for file in files {
        let tag = match file.status {
            FileStatus::Added => "ADD",
            FileStatus::Modified => "MOD",
            FileStatus::Deleted => "DEL",
            FileStatus::Renamed => "REN",
        };
        println!(
            "  [{tag}] {} (+{}/-{}, {} hunk(s))",
            file.path,
            file.additions(),
            file.deletions(),
            file.hunks.len()
        );
    }
}
