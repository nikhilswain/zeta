// SPDX-License-Identifier: GPL-3.0-or-later
//! Port manager page: the ports apps listen on, one row per app and port.

use std::net::IpAddr;

/// One listening socket, as read from Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInput {
    pub port: u16,
    pub address: IpAddr,
    pub pid: u32,
    pub process: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortRow {
    pub port: u16,
    pub process: String,
    pub pid: u32,
    /// "All interfaces", "This PC only" or the addresses.
    pub reach: String,
    /// Other devices on the network may connect.
    pub open: bool,
}

/// One row per port and app (its IPv4 and IPv6 sockets together), by port,
/// keeping those that match `query`: a port or PID that starts with it, or
/// an app name that contains it.
pub fn port_rows(listeners: &[PortInput], query: &str) -> Vec<PortRow> {
    let mut rows: Vec<(u16, u32, Option<String>, Vec<IpAddr>)> = Vec::new();
    for listener in listeners {
        match rows
            .iter_mut()
            .find(|row| row.0 == listener.port && row.1 == listener.pid)
        {
            Some(row) => {
                if !row.3.contains(&listener.address) {
                    row.3.push(listener.address);
                }
            }
            None => rows.push((
                listener.port,
                listener.pid,
                listener.process.clone(),
                vec![listener.address],
            )),
        }
    }
    rows.sort_by_key(|row| (row.0, row.1));
    let query = query.trim().to_lowercase();
    rows.into_iter()
        .map(|(port, pid, process, addresses)| PortRow {
            port,
            // Windows names services only to an admin.
            process: process.unwrap_or_else(|| "Windows service".into()),
            pid,
            open: addresses.iter().any(|a| !a.is_loopback()),
            reach: reach(&addresses),
        })
        .filter(|row| {
            query.is_empty()
                || row.port.to_string().starts_with(&query)
                || row.pid.to_string().starts_with(&query)
                || row.process.to_lowercase().contains(&query)
        })
        .collect()
}

fn reach(addresses: &[IpAddr]) -> String {
    if addresses.iter().any(IpAddr::is_unspecified) {
        "All interfaces".into()
    } else if addresses.iter().all(IpAddr::is_loopback) {
        "This PC only".into()
    } else {
        addresses
            .iter()
            .map(IpAddr::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// "12 open".
pub fn summary(count: usize) -> String {
    match count {
        1 => "1 port open".into(),
        n => format!("{n} ports open"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(port: u16, address: &str, pid: u32, process: Option<&str>) -> PortInput {
        PortInput {
            port,
            address: address.parse().unwrap(),
            pid,
            process: process.map(Into::into),
        }
    }

    #[test]
    fn one_row_per_app_and_port_sorted_by_port() {
        let listeners = [
            at(3000, "0.0.0.0", 30, Some("node.exe")),
            at(135, "::", 20, None),
            at(3000, "::", 30, Some("node.exe")),
            at(51100, "127.0.0.1", 40, Some("Helper.exe")),
            at(8080, "192.168.1.5", 50, Some("python.exe")),
        ];
        let rows = port_rows(&listeners, "");
        let ports: Vec<u16> = rows.iter().map(|r| r.port).collect();
        assert_eq!(ports, [135, 3000, 8080, 51100]);
        assert_eq!(rows[0].process, "Windows service");
        assert_eq!(rows[1].reach, "All interfaces");
        assert!(rows[1].open);
        assert_eq!(rows[2].reach, "192.168.1.5");
        assert_eq!(rows[3].reach, "This PC only");
        assert!(!rows[3].open);
    }

    #[test]
    fn search_by_port_pid_or_name() {
        let listeners = [
            at(3000, "0.0.0.0", 30, Some("node.exe")),
            at(445, "0.0.0.0", 4, Some("System")),
        ];
        assert_eq!(port_rows(&listeners, "30").len(), 1);
        assert_eq!(port_rows(&listeners, "NODE")[0].port, 3000);
        assert_eq!(port_rows(&listeners, "4")[0].port, 445);
        assert!(port_rows(&listeners, "zzz").is_empty());
    }
}
