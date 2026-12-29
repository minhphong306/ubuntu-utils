mod nm;
mod openvpn3;
mod profiles;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Which backend manages a VPN entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// OpenVPN 3 Linux client (`openvpn3`).
    OpenVpn3,
    /// NetworkManager connection profile (`nmcli`).
    NetworkManager,
}

impl Backend {
    pub fn label(&self) -> &'static str {
        match self {
            Self::OpenVpn3 => "OpenVPN 3",
            Self::NetworkManager => "NetworkManager",
        }
    }
}

/// How a disconnected entry can be brought back up.
#[derive(Debug, Clone)]
pub enum ConnectTarget {
    /// `openvpn3 session-start --config <file>`
    OpenVpnFile(PathBuf),
    /// `openvpn3 session-start --config-path <dbus path>`
    OpenVpnImported(String),
    /// `nmcli connection up uuid <id>`
    NetworkManager,
}

/// One row in the VPN list: a running session or a connectable profile.
#[derive(Debug, Clone)]
pub struct Vpn {
    pub backend: Backend,
    /// Identifier for disconnect: an OpenVPN 3 session path or a
    /// NetworkManager connection UUID.
    pub id: String,
    pub name: String,
    /// Tunnel device while connected (`tun0`, `wg0`).
    pub device: Option<String>,
    /// Remote endpoint, e.g. `udp:203.0.113.10:1194`.
    pub remote: Option<String>,
    pub connected: bool,
    /// Present when this entry can be (re)connected.
    pub connect: Option<ConnectTarget>,
}

/// Add an `.ovpn` file to the remembered profiles (file picker).
pub fn add_profile(store_path: &Path, file: PathBuf) -> std::io::Result<()> {
    profiles::remember(store_path, &[file])
}

/// Snapshot of every VPN the machine knows about, active first.
pub fn list(store_path: &Path) -> Vec<Vpn> {
    let mut out = Vec::new();
    let mut active_files: HashSet<PathBuf> = HashSet::new();
    let mut active_names: HashSet<String> = HashSet::new();

    let sessions = openvpn3::sessions().unwrap_or_else(|err| {
        eprintln!("ubuntu-utils: openvpn3 sessions-list: {err}");
        Vec::new()
    });
    let seen_files: Vec<PathBuf> = sessions.iter().filter_map(|s| s.config_file()).collect();
    if let Err(err) = profiles::remember(store_path, &seen_files) {
        eprintln!("ubuntu-utils: could not save vpn profiles: {err}");
    }
    for s in sessions {
        if let Some(file) = s.config_file() {
            active_files.insert(file);
        }
        if let Some(name) = &s.config_name {
            active_names.insert(name.clone());
        }
        out.push(Vpn {
            backend: Backend::OpenVpn3,
            id: s.path.clone(),
            name: s.display_name(),
            device: s.device.clone(),
            remote: s.remote.clone(),
            connected: true,
            connect: None,
        });
    }

    match openvpn3::configs() {
        Ok(configs) => {
            for cfg in configs {
                if active_names.contains(&cfg.name) {
                    continue;
                }
                out.push(Vpn {
                    backend: Backend::OpenVpn3,
                    id: cfg.path.clone(),
                    name: cfg.name,
                    device: None,
                    remote: None,
                    connected: false,
                    connect: Some(ConnectTarget::OpenVpnImported(cfg.path)),
                });
            }
        }
        Err(err) => eprintln!("ubuntu-utils: openvpn3 configs-list: {err}"),
    }

    let mut remembered = profiles::load(store_path);
    remembered.sort_by_key(|p| std::cmp::Reverse(p.last_seen));
    for p in remembered {
        if !p.path.exists() || active_files.contains(&p.path) {
            continue;
        }
        out.push(Vpn {
            backend: Backend::OpenVpn3,
            id: p.path.display().to_string(),
            name: p.name,
            device: None,
            remote: None,
            connected: false,
            connect: Some(ConnectTarget::OpenVpnFile(p.path)),
        });
    }

    match nm::connections() {
        Ok(conns) => {
            for c in conns {
                out.push(Vpn {
                    backend: Backend::NetworkManager,
                    id: c.uuid.clone(),
                    name: c.name,
                    device: c.device,
                    remote: None,
                    connected: c.active,
                    connect: Some(ConnectTarget::NetworkManager),
                });
            }
        }
        Err(err) => eprintln!("ubuntu-utils: nmcli: {err}"),
    }

    out.sort_by_key(|v| !v.connected);
    out
}

pub fn disconnect(vpn: &Vpn) -> Result<(), String> {
    match vpn.backend {
        Backend::OpenVpn3 => openvpn3::disconnect(&vpn.id),
        Backend::NetworkManager => nm::down(&vpn.id),
    }
}

pub fn connect(vpn: &Vpn) -> Result<(), String> {
    match &vpn.connect {
        Some(ConnectTarget::OpenVpnFile(path)) => {
            openvpn3::connect_file(&path.display().to_string())
        }
        Some(ConnectTarget::OpenVpnImported(path)) => openvpn3::connect_imported(path),
        Some(ConnectTarget::NetworkManager) => nm::up(&vpn.id),
        None => Err("this entry cannot be connected from here".to_string()),
    }
}
