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
        let normalized = path.to_string_lossy().replace('\\', "/");
        let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
        config.source_path = Some(normalized.to_ascii_lowercase());
        Ok(config)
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
}
