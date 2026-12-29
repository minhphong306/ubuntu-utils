use std::path::PathBuf;

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// `~/.config/ubuntu-utils` (or `$XDG_CONFIG_HOME/ubuntu-utils`)
pub fn config_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d).join("ubuntu-utils"),
        _ => home_dir().join(".config").join("ubuntu-utils"),
    }
}

/// `~/.local/share/ubuntu-utils` (or `$XDG_DATA_HOME/ubuntu-utils`)
pub fn data_dir() -> PathBuf {
    match std::env::var_os("XDG_DATA_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d).join("ubuntu-utils"),
        _ => home_dir().join(".local").join("share").join("ubuntu-utils"),
    }
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn clipboard_history_file() -> PathBuf {
    data_dir().join("clipboard-history.json")
}

/// Remembered `.ovpn` files seen in OpenVPN 3 sessions, for reconnect.
pub fn vpn_profiles_file() -> PathBuf {
    data_dir().join("vpn-profiles.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_file_is_toml() {
        assert!(config_file().ends_with("ubuntu-utils/config.toml"));
    }

    #[test]
    fn history_file_is_json() {
        assert!(clipboard_history_file().ends_with("ubuntu-utils/clipboard-history.json"));
    }
}
