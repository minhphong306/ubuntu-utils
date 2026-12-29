//! OpenVPN 3 Linux client (`openvpn3`) integration.
//!
//! Sessions and imported configuration profiles are queried through the
//! `openvpn3` CLI. `sessions-list` only offers a text table, so it is
//! parsed; `configs-list --json` already returns structured data.

use std::io;
use std::path::PathBuf;
use std::process::Command;

/// One running OpenVPN 3 session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    /// D-Bus object path, e.g. `/net/openvpn/v3/sessions/<id>`.
    pub path: String,
    pub owner: String,
    pub device: Option<String>,
    /// `Config name` field — either an imported profile name or the
    /// `.ovpn` file the session was started from.
    pub config_name: Option<String>,
    /// Remote endpoint, e.g. `udp:203.0.113.10:1194`.
    pub remote: Option<String>,
    pub status: Option<String>,
}

impl Session {
    /// Path to the `.ovpn` file this session was started from, if the
    /// config name is a filesystem path (file-based session).
    pub fn config_file(&self) -> Option<PathBuf> {
        let name = self.config_name.as_deref()?;
        name.starts_with('/').then(|| PathBuf::from(name))
    }

    /// Human-readable name: config name if present (file stem when it is
    /// a path), else the session id.
    pub fn display_name(&self) -> String {
        match self.config_name.as_deref() {
            Some(name) if name.starts_with('/') => PathBuf::from(name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| name.to_string()),
            Some(name) => name.to_string(),
            None => self
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&self.path)
                .to_string(),
        }
    }
}

/// An imported (persistent) OpenVPN 3 configuration profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedConfig {
    /// D-Bus object path usable with `session-start --config-path`.
    pub path: String,
    pub name: String,
}

fn run(args: &[&str]) -> Result<String, String> {
    match Command::new("openvpn3").args(args).output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).to_string()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("openvpn3 exited with {}", out.status)
            } else {
                err
            })
        }
        Err(err) => Err(format!("could not run openvpn3: {err}")),
    }
}

/// Split a line into columns at runs of 2+ spaces, then split each column
/// at its first `:` into a `(key, value)` pair.
fn parse_line(line: &str) -> Vec<(String, String)> {
    let mut columns = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ' ' && chars.peek() == Some(&' ') {
            columns.push(current.trim().to_string());
            current.clear();
            while chars.peek() == Some(&' ') {
                chars.next();
            }
        } else {
            current.push(c);
        }
    }
    columns.push(current.trim().to_string());
    columns
        .into_iter()
        .filter_map(|col| {
            let (key, value) = col.split_once(':')?;
            Some((key.trim().to_string(), value.trim().to_string()))
        })
        .collect()
}

/// Parse `openvpn3 sessions-list` output into sessions.
pub fn parse_sessions(input: &str) -> Vec<Session> {
    let mut sessions = Vec::new();
    let mut current: Option<Session> = None;
    for line in input.lines() {
        if line.trim_start_matches('-').is_empty() && line.contains('-') {
            // Separator row of dashes: closes the current block.
            if let Some(session) = current.take()
                && session.path.starts_with('/')
            {
                sessions.push(session);
            }
            continue;
        }
        for (key, value) in parse_line(line) {
            match key.as_str() {
                "Path" => {
                    if let Some(session) = current.take()
                        && session.path.starts_with('/')
                    {
                        sessions.push(session);
                    }
                    current = Some(Session {
                        path: value.clone(),
                        ..Session::default()
                    });
                }
                "Owner" => {
                    if let Some(session) = &mut current {
                        session.owner = value;
                    }
                }
                "Device" => {
                    if let Some(session) = &mut current {
                        session.device = Some(value);
                    }
                }
                "Config name" => {
                    if let Some(session) = &mut current {
                        // May carry a suffix like "(Config not available)".
                        let name = value.split('(').next().unwrap_or("").trim();
                        session.config_name = (!name.is_empty()).then(|| name.to_string());
                    }
                }
                "Connected to" => {
                    if let Some(session) = &mut current {
                        session.remote = Some(value);
                    }
                }
                "Status" => {
                    if let Some(session) = &mut current {
                        session.status = Some(value);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(session) = current
        && session.path.starts_with('/')
    {
        sessions.push(session);
    }
    sessions
}

/// Parse `openvpn3 configs-list --json` output (`{ "<path>": {"name": …} }`).
pub fn parse_configs(input: &str) -> Vec<ImportedConfig> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(input)
    else {
        return Vec::new();
    };
    let mut configs: Vec<ImportedConfig> = map
        .into_iter()
        .filter_map(|(path, value)| {
            let name = value.get("name")?.as_str()?.to_string();
            Some(ImportedConfig { path, name })
        })
        .collect();
    configs.sort_by(|a, b| a.name.cmp(&b.name));
    configs
}

pub fn sessions() -> io::Result<Vec<Session>> {
    run(&["sessions-list"])
        .map(|out| parse_sessions(&out))
        .map_err(io::Error::other)
}

pub fn configs() -> io::Result<Vec<ImportedConfig>> {
    run(&["configs-list", "--json"])
        .map(|out| parse_configs(&out))
        .map_err(io::Error::other)
}

/// Disconnect a running session by its object path.
pub fn disconnect(session_path: &str) -> Result<(), String> {
    run(&[
        "session-manage",
        "--disconnect",
        "--session-path",
        session_path,
    ])
    .map(|_| ())
}

/// Start a session from a local `.ovpn` file.
pub fn connect_file(path: &str) -> Result<(), String> {
    run(&["session-start", "--config", path, "--background"]).map(|_| ())
}

/// Start a session from an imported configuration profile.
pub fn connect_imported(config_path: &str) -> Result<(), String> {
    run(&[
        "session-start",
        "--config-path",
        config_path,
        "--background",
    ])
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
-----------------------------------------------------------------------------
        Path: /net/openvpn/v3/sessions/mock0123456789abcdef0123456789abc
     Created: 2025-01-15 10:30:00                       PID: 1234
       Owner: jdoe                                   Device: tun0
 Config name: /home/jdoe/vpn/work.ovpn  (Config not available)
Connected to: udp:203.0.113.10:1194
      Status: Connection, Client connected
-----------------------------------------------------------------------------
";

    #[test]
    fn parses_one_session() {
        let sessions = parse_sessions(SAMPLE);
        assert_eq!(sessions.len(), 1);
        let s = &sessions[0];
        assert_eq!(
            s.path,
            "/net/openvpn/v3/sessions/mock0123456789abcdef0123456789abc"
        );
        assert_eq!(s.owner, "jdoe");
        assert_eq!(s.device.as_deref(), Some("tun0"));
        assert_eq!(s.config_name.as_deref(), Some("/home/jdoe/vpn/work.ovpn"));
        assert_eq!(s.remote.as_deref(), Some("udp:203.0.113.10:1194"));
        assert_eq!(s.status.as_deref(), Some("Connection, Client connected"));
        assert_eq!(s.display_name(), "work");
    }

    #[test]
    fn config_file_only_for_paths() {
        let sessions = parse_sessions(SAMPLE);
        assert_eq!(
            sessions[0].config_file(),
            Some(PathBuf::from("/home/jdoe/vpn/work.ovpn"))
        );
        let mut imported = sessions[0].clone();
        imported.config_name = Some("work-vpn".to_string());
        assert_eq!(imported.config_file(), None);
    }

    #[test]
    fn parses_two_sessions() {
        let input = SAMPLE.replace(
            "/net/openvpn/v3/sessions/mock0123456789abcdef0123456789abc",
            "/net/openvpn/v3/sessions/aaaa",
        ) + &SAMPLE.replace(
            "/net/openvpn/v3/sessions/mock0123456789abcdef0123456789abc",
            "/net/openvpn/v3/sessions/bbbb",
        );
        assert_eq!(parse_sessions(&input).len(), 2);
    }

    #[test]
    fn parses_configs_json() {
        let json = r#"{
            "/net/openvpn/v3/configuration/abc": {"name": "work", "valid": true},
            "/net/openvpn/v3/configuration/def": {"name": "home", "valid": true}
        }"#;
        let configs = parse_configs(json);
        assert_eq!(configs.len(), 2);
        assert_eq!(configs[0].name, "home");
        assert_eq!(configs[1].path, "/net/openvpn/v3/configuration/abc");
    }

    #[test]
    fn empty_outputs() {
        assert!(parse_sessions("").is_empty());
        assert!(parse_configs("{}").is_empty());
        assert!(parse_configs("not json").is_empty());
    }
}
