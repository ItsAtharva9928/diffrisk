//! Loads and validates optional `.diffrisk.toml` overrides and custom rules.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

/// Default config filename looked up in the current working directory.
pub const DEFAULT_CONFIG_PATH: &str = ".diffrisk.toml";

/// User overrides and custom rules loaded from `.diffrisk.toml`.
///
/// `#[serde(default)]` lets users specify only the fields they care about.
/// `#[serde(deny_unknown_fields)]` catches typos (like `disabel = [...]`) early.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Path patterns to skip completely (e.g. `"vendor/"`, `"*.gen.ts"`).
    pub ignore: Vec<String>,
    /// Rule IDs (built-in or custom) to suppress.
    pub disable: Vec<String>,
    /// Point-weight overrides keyed by built-in rule ID.
    pub weights: BTreeMap<String, u16>,
    /// Team-specific custom rules.
    pub rules: Vec<CustomRule>,
    /// Normalized path of the active config file (never parsed from TOML).
    #[serde(skip)]
    pub source_path: Option<String>,
}

/// One user-defined rule in `[[rules]]` inside `.diffrisk.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRule {
    pub id: String,
    pub points: u16,
    pub summary: String,
    /// Matches if the lowercase file path contains any of these substrings.
    #[serde(default)]
    pub path_contains: Vec<String>,
    /// Matches if any added line (lowercase) contains any of these substrings.
    #[serde(default)]
    pub line_contains: Vec<String>,
}

impl Config {
    /// Loads `.diffrisk.toml` from the current directory if it exists,
    /// otherwise returns an empty default config.
    pub fn load_default() -> Result<Self, String> {
        let path = Path::new(DEFAULT_CONFIG_PATH);
        if path.exists() {
            Self::load_from_path(path)
        } else {
            Ok(Self::default())
        }
    }

    /// Reads, parses, and validates a config file from `path`.
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
        let mut config = Self::parse_toml(&content)
            .map_err(|err| format!("invalid {}: {err}", path.display()))?;
        config.set_source_path(&path.to_string_lossy());
        Ok(config)
    }

    /// Sets `source_path` to the normalized form of `raw`.
    pub fn set_source_path(&mut self, raw: &str) {
        self.source_path = Some(normalize_source_path(raw));
    }

    /// Parses TOML text and validates custom rules.
    ///
    /// Keeping this separate from filesystem I/O makes unit testing trivial.
    pub fn parse_toml(input: &str) -> Result<Self, String> {
        let config: Config = toml::from_str(input).map_err(|err| err.to_string())?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), String> {
        for (idx, rule) in self.rules.iter().enumerate() {
            if rule.id.trim().is_empty() {
                return Err(format!("rules[{idx}].id cannot be empty"));
            }
            if rule.summary.trim().is_empty() {
                return Err(format!("rules[{idx}].summary cannot be empty"));
            }
            if rule.path_contains.is_empty() && rule.line_contains.is_empty() {
                return Err(format!(
                    "rules[{idx}] (`{}`) needs at least one `path_contains` or `line_contains` pattern",
                    rule.id
                ));
            }
        }
        Ok(())
    }

    /// Returns `true` if `path_lower` matches any pattern in `ignore`.
    ///
    /// Supports three simple forms without pulling in a glob/regex crate:
    /// - trailing `/` (e.g. `"vendor/"`): directory segment anywhere in path
    /// - leading `*.` (e.g. `"*.snap"`): file extension suffix
    /// - anything else: exact match or substring
    pub fn is_ignored(&self, path_lower: &str) -> bool {
        self.ignore.iter().any(|raw| {
            let pat = raw.to_ascii_lowercase();
            if pat.ends_with('/') {
                path_lower.starts_with(&pat) || path_lower.contains(&format!("/{pat}"))
            } else if let Some(ext) = pat.strip_prefix("*.") {
                path_lower.ends_with(&format!(".{ext}"))
            } else {
                path_lower == pat || path_lower.contains(&pat)
            }
        })
    }

    /// Returns `true` if `path_lower` is `.diffrisk.toml` (at any directory depth)
    /// or matches the active `--config` file path.
    /// Protected config files cannot be hidden by `ignore`.
    pub fn is_protected_config(&self, path_lower: &str) -> bool {
        path_lower == DEFAULT_CONFIG_PATH
            || path_lower.ends_with(&format!("/{DEFAULT_CONFIG_PATH}"))
            || self.source_path.as_deref() == Some(path_lower)
    }

    /// Returns `true` if `rule_id` is listed under `disable`.
    pub fn is_disabled(&self, rule_id: &str) -> bool {
        self.disable.iter().any(|id| id == rule_id)
    }

    /// Returns the overridden weight for `rule_id`, or `default_points` if unset.
    pub fn weight_for(&self, rule_id: &str, default_points: u16) -> u16 {
        self.weights.get(rule_id).copied().unwrap_or(default_points)
    }
}

/// Normalizes a config path: converts `\` to `/`, collapses `.`/`..` segments,
/// strips the current working directory prefix when inside cwd, and lowercases.
pub fn normalize_source_path(raw: &str) -> String {
    let slashed = raw.replace('\\', "/");
    let is_abs = slashed.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in slashed.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if !matches!(parts.last(), Some(&"..")) && (is_abs || !parts.is_empty()) {
                    parts.pop();
                } else if !is_abs {
                    parts.push("..");
                }
            }
            _ => parts.push(seg),
        }
    }
    let mut normalized = if is_abs {
        format!("/{}", parts.join("/"))
    } else {
        parts.join("/")
    };
    if let Ok(cwd) = std::env::current_dir() {
        let cwd_str = cwd.to_string_lossy().replace('\\', "/");
        let cwd_prefix = format!("{}/", cwd_str.trim_end_matches('/'));
        if normalized
            .get(..cwd_prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(&cwd_prefix))
        {
            normalized = normalized[cwd_prefix.len()..].to_string();
        }
    }
    normalized.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_empty_and_full_config() {
        let empty = Config::parse_toml("").expect("empty config is valid");
        assert!(empty.ignore.is_empty());
        assert!(empty.rules.is_empty());

        let raw = r#"
ignore = ["vendor/", "*.gen.ts"]
disable = ["line/error-swallow"]

[weights]
"path/auth" = 55

[[rules]]
id = "custom/prod-host"
points = 35
summary = "hardcoded prod API endpoint"
line_contains = ["api.prod.internal"]
"#;
        let cfg = Config::parse_toml(raw).expect("valid config");
        assert!(cfg.is_ignored("vendor/foo.rs"));
        assert!(cfg.is_ignored("pkg/vendor/foo.rs"));
        assert!(cfg.is_ignored("src/schema.gen.ts"));
        assert!(!cfg.is_ignored("src/auth.rs"));
        assert!(cfg.is_disabled("line/error-swallow"));
        assert_eq!(cfg.weight_for("path/auth", 40), 55);
        assert_eq!(cfg.weight_for("path/ci", 35), 35);
        assert_eq!(cfg.rules.len(), 1);
    }

    #[test]
    fn rejects_unknown_fields_and_matcherless_custom_rules() {
        let typo = r#"disabel = ["path/auth"]"#;
        assert!(Config::parse_toml(typo).is_err());

        let missing_matchers = r#"
[[rules]]
id = "custom/empty"
points = 10
summary = "no matchers"
"#;
        assert!(Config::parse_toml(missing_matchers).is_err());
    }

    #[test]
    fn normalizes_source_path_variants() {
        assert_eq!(
            normalize_source_path("././.diffrisk.toml"),
            ".diffrisk.toml"
        );
        assert_eq!(
            normalize_source_path("a/../configs/Policy.toml"),
            "configs/policy.toml"
        );
        assert_eq!(
            normalize_source_path(r"configs\.diffrisk.toml"),
            "configs/.diffrisk.toml"
        );
        assert_eq!(normalize_source_path("../escape.toml"), "../escape.toml");

        let cwd = std::env::current_dir().expect("cwd");
        let abs_inside = cwd.join("configs").join("policy.toml");
        assert_eq!(
            normalize_source_path(&abs_inside.to_string_lossy()),
            "configs/policy.toml"
        );
    }
}
