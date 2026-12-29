//! NetworkManager VPN profiles via `nmcli`.
//!
//! Only connection types that represent tunnels are listed (`vpn` plugin
//! profiles such as openvpn/openconnect/… and `wireguard`). Plain `tun`
//! device connections are skipped — those belong to external managers
//! like OpenVPN 3 and are reported by the openvpn3 backend instead.

use std::collections::HashMap;
use std::io;
use std::process::Command;

/// A NetworkManager connection profile of a VPN-ish type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub name: String,
    /// UUID is used for up/down actions; names are not unique.
    pub uuid: String,
    /// `vpn`, `wireguard`, …
    pub kind: String,
    /// Tunnel device while active (`tun0`, `wg0`); empty when down.
    pub device: Option<String>,
    pub active: bool,
}

fn run(args: &[&str]) -> Result<String, String> {
    match Command::new("nmcli").args(args).output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).to_string()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("nmcli exited with {}", out.status)
            } else {
                err
            })
        }
        Err(err) => Err(format!("could not run nmcli: {err}")),
    }
}

/// Split a `nmcli -t` line on `:` while honouring `\:` and `\\` escapes.
fn split_escaped(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                current.push(next);
            }
        } else if c == ':' {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    fields.push(current);
    fields
}

fn is_vpn_type(kind: &str) -> bool {
    matches!(kind, "vpn" | "wireguard")
}

/// Parse `nmcli -t -f NAME,UUID,TYPE,DEVICE connection show [--active]`.
fn parse_connections(input: &str) -> Vec<Connection> {
    input
        .lines()
        .filter_map(|line| {
            let fields = split_escaped(line);
            if fields.len() < 4 || !is_vpn_type(&fields[2]) {
                return None;
            }
            Some(Connection {
                name: fields[0].clone(),
                uuid: fields[1].clone(),
                kind: fields[2].clone(),
                device: (!fields[3].is_empty()).then(|| fields[3].clone()),
                active: false,
            })
        })
        .collect()
}

/// All VPN-capable NetworkManager profiles, with the active ones flagged.
pub fn connections() -> io::Result<Vec<Connection>> {
    let fields = &["-t", "-f", "NAME,UUID,TYPE,DEVICE", "connection", "show"];
    let all = run(fields).map_err(io::Error::other)?;
    let active_out = run(&[
        fields[0], fields[1], fields[2], fields[3], fields[4], "--active",
    ])
    .map_err(io::Error::other)?;

    let mut active: HashMap<String, String> = HashMap::new();
    for line in active_out.lines() {
        let f = split_escaped(line);
        if f.len() >= 4 {
            active.insert(f[1].clone(), f[3].clone());
        }
    }

    let mut conns = parse_connections(&all);
    for conn in &mut conns {
        if let Some(device) = active.get(&conn.uuid) {
            conn.active = true;
            conn.device = (!device.is_empty()).then(|| device.clone());
        }
    }
    Ok(conns)
}

pub fn up(uuid: &str) -> Result<(), String> {
    run(&["connection", "up", "uuid", uuid]).map(|_| ())
}

pub fn down(uuid: &str) -> Result<(), String> {
    run(&["connection", "down", "uuid", uuid]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_respects_escapes() {
        assert_eq!(
            split_escaped(r"my\:vpn:uuid-1:vpn:tun0"),
            vec!["my:vpn", "uuid-1", "vpn", "tun0"]
        );
        assert_eq!(
            split_escaped("a:b:c:"),
            vec![
                "a".to_string(),
                "b".to_string(),
                "c".to_string(),
                String::new()
            ]
        );
    }

    #[test]
    fn keeps_only_vpn_types() {
        let input = "\
work-vpn:uuid-1:vpn:
wg-home:uuid-2:wireguard:wg0
WiFi:uuid-3:802-11-wireless:wlp0
tun0:uuid-4:tun:tun0
";
        let conns = parse_connections(input);
        assert_eq!(conns.len(), 2);
        assert_eq!(conns[0].name, "work-vpn");
        assert!(!conns[0].active);
        assert_eq!(conns[1].device.as_deref(), Some("wg0"));
    }
}
