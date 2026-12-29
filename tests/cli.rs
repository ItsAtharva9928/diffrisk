use std::process::{Command, Stdio};

fn diffrisk() -> Command {
    Command::new(env!("CARGO_BIN_EXE_diffrisk"))
}

#[test]
fn file_text_and_explain_flags() {
    let plain = diffrisk()
        .args(["--file", "tests/fixtures/sample.diff"])
        .output()
        .expect("run diffrisk");
    assert!(plain.status.success());
    let stdout = String::from_utf8_lossy(&plain.stdout);
    assert!(stdout.contains("RISK: HIGH (score 60/100)"));
    assert!(stdout.contains("BUDGET: PASS"));
    assert!(!stdout.contains("(path/auth)"));

    let explained = diffrisk()
        .args(["--file", "tests/fixtures/sample.diff", "--explain"])
        .output()
        .expect("run diffrisk --explain");
    assert!(explained.status.success());
    let explained_out = String::from_utf8_lossy(&explained.stdout);
    assert!(explained_out.contains("+40"));
    assert!(explained_out.contains("(path/auth)"));
}

#[test]
fn json_and_markdown_formats_work_on_fixtures() {
    let json = diffrisk()
        .args([
            "--file",
            "tests/fixtures/ci_supply_chain.diff",
            "--format",
            "json",
        ])
        .output()
        .expect("run diffrisk --format json");
    assert!(json.status.success());
    let val: serde_json::Value = serde_json::from_slice(&json.stdout).expect("valid json output");
    assert_eq!(val["risk_level"], "HIGH");
    assert_eq!(val["score"], 100);
    assert_eq!(val["budget_passed"], true);
    assert_eq!(val["metrics"]["blast_radius"]["files_changed"], 1);

    let md = diffrisk()
        .args([
            "--file",
            "tests/fixtures/large_agent_pr.diff",
            "--format",
            "md",
        ])
        .output()
        .expect("run diffrisk --format md");
    assert!(md.status.success());
    let md_out = String::from_utf8_lossy(&md.stdout);
    assert!(md_out.contains("**diffrisk:** `LOW`"));
    assert!(md_out.contains("22 prod line(s) (ratio 0.00) (needs review)"));
}

#[test]
fn budget_flags_fail_with_exit_code_1() {
    let risk_fail = diffrisk()
        .args(["--file", "tests/fixtures/sample.diff", "--max-risk", "med"])
        .output()
        .expect("run --max-risk med");
    assert_eq!(risk_fail.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&risk_fail.stdout).contains("BUDGET: FAIL"));

    let risk_pass = diffrisk()
        .args(["--file", "tests/fixtures/sample.diff", "--max-risk", "high"])
        .output()
        .expect("run --max-risk high");
    assert!(risk_pass.status.success());

    let files_fail = diffrisk()
        .args(["--file", "tests/fixtures/sample.diff", "--max-files", "2"])
        .output()
        .expect("run --max-files 2");
    assert_eq!(files_fail.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&files_fail.stdout).contains("exceeds max-files 2"));
}

#[test]
fn rules_subcommand_outputs_text_and_json() {
    let text = diffrisk().arg("rules").output().expect("run rules");
    assert!(text.status.success());
    assert!(String::from_utf8_lossy(&text.stdout).contains("Built-in rules (24):"));

    let json = diffrisk()
        .args(["rules", "--format", "json"])
        .output()
        .expect("run rules --format json");
    assert!(json.status.success());
    let val: serde_json::Value = serde_json::from_slice(&json.stdout).expect("valid rules json");
    assert_eq!(val["rules"].as_array().unwrap().len(), 24);
}

#[test]
fn reads_diff_from_stdin_pipe() {
    use std::io::Write;

    let sample = include_str!("fixtures/sample.diff");
    let mut child = diffrisk()
        .args(["--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn diffrisk with stdin");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(sample.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait diffrisk");
    assert!(out.status.success());
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(val["risk_level"], "HIGH");
    assert_eq!(val["metrics"]["blast_radius"]["files_changed"], 3);
}
