//! Parses unified `git diff` text into structured Rust types.

/// Whether a file was added, modified, deleted, or renamed in a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// One line inside a diff hunk (without its leading `+`, `-`, or ` ` marker).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    Context(String),
    Added(String),
    Removed(String),
}

/// A contiguous changed section inside a file, starting at an `@@ ... @@` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// All changes recorded for a single file in a unified diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub hunks: Vec<Hunk>,
}

impl FileDiff {
    /// Counts lines added (`+`) across every hunk in this file.
    pub fn additions(&self) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|line| matches!(line, DiffLine::Added(_)))
            .count()
    }

    /// Counts lines removed (`-`) across every hunk in this file.
    pub fn deletions(&self) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|line| matches!(line, DiffLine::Removed(_)))
            .count()
    }
}

/// Parses the output of `git diff` into a list of `FileDiff` values.
///
/// Pure function: same input always yields the exact same output, never panics.
pub fn parse_diff(input: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut current_file: Option<FileDiff> = None;
    let mut current_hunk: Option<Hunk> = None;

    for line in input.lines() {
        // Every file section in `git diff` starts with `diff --git a/... b/...`.
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_file(&mut files, &mut current_file, &mut current_hunk);
            let (old_path, new_path) = parse_git_header_paths(rest);
            current_file = Some(FileDiff {
                path: new_path,
                old_path,
                status: FileStatus::Modified,
                hunks: Vec::new(),
            });
            continue;
        }

        // Ignore anything before the first `diff --git` line.
        let Some(file) = current_file.as_mut() else {
            continue;
        };

        // Start a new hunk on every `@@ ... @@` header.
        if line.starts_with("@@ ") {
            if let Some(hunk) = current_hunk.take() {
                file.hunks.push(hunk);
            }
            current_hunk = Some(Hunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
            continue;
        }

        // Inside a hunk, treat `+`, `-`, and ` ` prefixes as diff lines.
        if let Some(hunk) = current_hunk.as_mut() {
            if line == r"\ No newline at end of file" {
                continue;
            } else if let Some(added) = line.strip_prefix('+') {
                hunk.lines.push(DiffLine::Added(added.to_string()));
            } else if let Some(removed) = line.strip_prefix('-') {
                hunk.lines.push(DiffLine::Removed(removed.to_string()));
            } else if let Some(context) = line.strip_prefix(' ') {
                hunk.lines.push(DiffLine::Context(context.to_string()));
            } else if line.is_empty() {
                // Some diff producers omit the leading space on blank context lines.
                hunk.lines.push(DiffLine::Context(String::new()));
            }
            continue;
        }

        // Outside a hunk, we are reading file metadata lines.
        if let Some(old) = line.strip_prefix("--- ") {
            if old == "/dev/null" {
                file.status = FileStatus::Added;
                file.old_path = None;
            } else if let Some(stripped) = old.strip_prefix("a/") {
                file.old_path = Some(stripped.to_string());
            }
        } else if let Some(new) = line.strip_prefix("+++ ") {
            if new == "/dev/null" {
                file.status = FileStatus::Deleted;
            } else if let Some(stripped) = new.strip_prefix("b/") {
                file.path = stripped.to_string();
            }
        } else if let Some(from) = line.strip_prefix("rename from ") {
            file.status = FileStatus::Renamed;
            file.old_path = Some(from.to_string());
        } else if let Some(to) = line.strip_prefix("rename to ") {
            file.status = FileStatus::Renamed;
            file.path = to.to_string();
        }
    }

    flush_file(&mut files, &mut current_file, &mut current_hunk);
    files
}

/// Pushes any in-progress hunk and file into `files`, resetting temporary state.
fn flush_file(
    files: &mut Vec<FileDiff>,
    current_file: &mut Option<FileDiff>,
    current_hunk: &mut Option<Hunk>,
) {
    if let Some(mut file) = current_file.take() {
        if let Some(hunk) = current_hunk.take() {
            file.hunks.push(hunk);
        }
        files.push(file);
    }
}

/// Extracts fallback `(old_path, new_path)` from `a/old b/new`.
fn parse_git_header_paths(header: &str) -> (Option<String>, String) {
    let mut parts = header.split_whitespace();
    let old_path = parts
        .next()
        .and_then(|s| s.strip_prefix("a/"))
        .map(str::to_string);
    let new_path = parts
        .next()
        .and_then(|s| s.strip_prefix("b/"))
        .unwrap_or(header)
        .to_string();
    (old_path, new_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_returns_no_files() {
        assert!(parse_diff("").is_empty());
    }

    #[test]
    fn parses_sample_fixture() {
        let raw = include_str!("../tests/fixtures/sample.diff");
        let files = parse_diff(raw);

        assert_eq!(files.len(), 3);

        // 1. Modified file
        let auth = &files[0];
        assert_eq!(auth.path, "src/auth.rs");
        assert_eq!(auth.status, FileStatus::Modified);
        assert_eq!(auth.additions(), 1);
        assert_eq!(auth.deletions(), 1);
        assert_eq!(auth.hunks.len(), 1);
        assert!(auth.hunks[0].lines.contains(&DiffLine::Removed(
            "    user.is_verified && user.has_active_session()".into()
        )));
        assert!(
            auth.hunks[0]
                .lines
                .contains(&DiffLine::Added("    user.has_active_session()".into()))
        );

        // 2. Added file
        let migration = &files[1];
        assert_eq!(migration.path, "migrations/0001_init.sql");
        assert_eq!(migration.status, FileStatus::Added);
        assert_eq!(migration.old_path, None);
        assert_eq!(migration.additions(), 3);
        assert_eq!(migration.deletions(), 0);

        // 3. Deleted file
        let old_cfg = &files[2];
        assert_eq!(old_cfg.path, "old_config.toml");
        assert_eq!(old_cfg.status, FileStatus::Deleted);
        assert_eq!(old_cfg.additions(), 0);
        assert_eq!(old_cfg.deletions(), 2);
    }

    #[test]
    fn parses_rename_without_hunks_and_ignores_no_newline_marker() {
        let raw = "\
diff --git a/old_name.rs b/new_name.rs
similarity index 100%
rename from old_name.rs
rename to new_name.rs
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -1 +1 @@
-hello
\\ No newline at end of file
+hello world
\\ No newline at end of file
";
        let files = parse_diff(raw);
        assert_eq!(files.len(), 2);

        assert_eq!(files[0].status, FileStatus::Renamed);
        assert_eq!(files[0].old_path.as_deref(), Some("old_name.rs"));
        assert_eq!(files[0].path, "new_name.rs");
        assert!(files[0].hunks.is_empty());

        assert_eq!(files[1].additions(), 1);
        assert_eq!(files[1].deletions(), 1);
        assert_eq!(files[1].hunks[0].lines.len(), 2);
    }
}
