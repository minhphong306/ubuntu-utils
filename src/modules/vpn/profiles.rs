//! Remembers `.ovpn` files that OpenVPN 3 sessions were started from.
//!
//! File-based sessions are anonymous: once disconnected, nothing refers
//! to the profile anymore. Persisting the seen paths lets the UI offer a
//! one-click reconnect for previously used profiles. Imported
//! (persistent) OpenVPN 3 profiles are listed separately via
//! `configs-list` and do not need this store.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    /// Display name (defaults to the file stem).
    pub name: String,
    pub path: PathBuf,
    /// Unix timestamp of when a session using this file was last seen.
    pub last_seen: i64,
}

pub fn load(path: &Path) -> Vec<Profile> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, profiles: &[Profile]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(profiles)?;
    std::fs::write(path, text)
}

/// Merge newly seen `.ovpn` paths into the store and persist it.
pub fn remember(store_path: &Path, seen: &[PathBuf]) -> io::Result<()> {
    if seen.is_empty() {
        return Ok(());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut profiles = load(store_path);
    for file in seen {
        match profiles.iter_mut().find(|p| p.path == *file) {
            Some(p) => p.last_seen = now,
            None => profiles.push(Profile {
                name: file
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| file.display().to_string()),
                path: file.clone(),
                last_seen: now,
            }),
        }
    }
    // Keep the list honest: drop files that no longer exist.
    profiles.retain(|p| p.path.exists());
    save(store_path, &profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remember_adds_and_dedups() {
        let dir = std::env::temp_dir().join(format!("ua-vpn-{}", std::process::id()));
        let store = dir.join("profiles.json");
        let file = PathBuf::from("/tmp/ua-vpn-test.ovpn");
        std::fs::write(&file, "client").unwrap();

        remember(&store, &[file.clone()]).unwrap();
        remember(&store, &[file.clone()]).unwrap();
        let profiles = load(&store);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "ua-vpn-test");

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&file);
    }
}
