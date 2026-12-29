use serde::Deserialize;

/// Top-level application configuration loaded from
/// `~/.config/ubuntu-utils/config.toml`. Missing file or missing keys
/// fall back to the defaults below.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub clipboard: ClipboardConfig,
    pub network: NetworkConfig,
    pub keep_awake: KeepAwakeConfig,
    pub vpn: VpnConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    pub enabled: bool,
    /// Maximum number of history entries kept in memory and on disk.
    pub max_entries: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct KeepAwakeConfig {
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct VpnConfig {
    pub enabled: bool,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_entries: 500,
        }
    }
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl Default for KeepAwakeConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl Default for VpnConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl Config {
    /// Load the configuration file. A missing or malformed file yields
    /// the defaults (a malformed file is logged).
    pub fn load() -> Self {
        let path = crate::paths::config_file();
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(cfg) => cfg,
                Err(err) => {
                    eprintln!("ubuntu-utils: invalid config at {}: {err}", path.display());
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_enable_everything() {
        let cfg = Config::default();
        assert!(cfg.clipboard.enabled);
        assert!(cfg.network.enabled);
        assert!(cfg.keep_awake.enabled);
        assert!(cfg.vpn.enabled);
        assert_eq!(cfg.clipboard.max_entries, 500);
    }

    #[test]
    fn empty_toml_yields_defaults() {
        let cfg: Config = toml::from_str("").unwrap();
        assert!(cfg.clipboard.enabled);
        assert_eq!(cfg.clipboard.max_entries, 500);
    }

    #[test]
    fn partial_toml_overrides_only_given_keys() {
        let cfg: Config = toml::from_str(
            r#"
            [clipboard]
            enabled = false
            max_entries = 42
            "#,
        )
        .unwrap();
        assert!(!cfg.clipboard.enabled);
        assert_eq!(cfg.clipboard.max_entries, 42);
        assert!(cfg.network.enabled);
        assert!(cfg.keep_awake.enabled);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let cfg: Config = toml::from_str("[nonsense]\nfoo = 1\n").unwrap();
        assert!(cfg.network.enabled);
    }
}
