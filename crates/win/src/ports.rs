// SPDX-License-Identifier: GPL-3.0-or-later
//! The TCP ports apps are listening on, and which app owns each, from the
//! table `netstat -ano` prints. Read-only; no admin needed.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows::Win32::Foundation::{CloseHandle, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use crate::{Error, Result};

/// One listening socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub address: IpAddr,
    pub pid: u32,
    /// The app's file name ("node.exe"), or `None` when Windows will not say
    /// (another user's or a protected process).
    pub process: Option<String>,
}

/// Every TCP port in the listening state, IPv4 and IPv6.
pub fn listening() -> Result<Vec<Listener>> {
    let mut found = Vec::new();
    for row in table::<MIB_TCPROW_OWNER_PID>(AF_INET.0.into())? {
        found.push(Listener {
            port: port(row.dwLocalPort),
            address: IpAddr::V4(Ipv4Addr::from(u32::from_be(row.dwLocalAddr))),
            pid: row.dwOwningPid,
            process: None,
        });
    }
    for row in table::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.0.into())? {
        found.push(Listener {
            port: port(row.dwLocalPort),
            address: IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)),
            pid: row.dwOwningPid,
            process: None,
        });
    }
    let mut names: HashMap<u32, Option<String>> = HashMap::new();
    for listener in &mut found {
        listener.process = names
            .entry(listener.pid)
            .or_insert_with(|| process_name(listener.pid))
            .clone();
    }
    Ok(found)
}

/// The port sits in the low 16 bits, in network order.
fn port(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

/// The rows of a listener table: a count, then the rows.
fn table<Row: Copy>(family: u32) -> Result<Vec<Row>> {
    let mut size = 0u32;
    let mut buffer: Vec<u64> = Vec::new();
    // The table can grow between the size query and the read: try again.
    for _ in 0..4 {
        // SAFETY: the buffer is `size` bytes, 8-aligned, owned for the call.
        let status = unsafe {
            GetExtendedTcpTable(
                (!buffer.is_empty()).then_some(buffer.as_mut_ptr().cast()),
                &mut size,
                false,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if status == NO_ERROR.0 && !buffer.is_empty() {
            // SAFETY: Windows wrote a count then that many rows; both are
            // read inside the buffer it reported filling. Rows sit after the
            // 4-byte count, aligned to the row.
            unsafe {
                let base = buffer.as_ptr().cast::<u8>();
                let count = base.cast::<u32>().read() as usize;
                let offset = std::mem::align_of::<Row>().max(4);
                let rows = base.add(offset).cast::<Row>();
                if offset + count * std::mem::size_of::<Row>() > size as usize {
                    return Err(Error::Unavailable("port table"));
                }
                return Ok((0..count).map(|i| rows.add(i).read_unaligned()).collect());
            }
        }
        buffer = vec![0u64; (size as usize).div_ceil(8) + 64];
        size = (buffer.len() * 8) as u32;
    }
    Err(Error::Unavailable("port table"))
}

fn process_name(pid: u32) -> Option<String> {
    match pid {
        0 => return Some("System Idle Process".into()),
        4 => return Some("System".into()),
        _ => {}
    }
    // SAFETY: a query-only handle, closed once; the name buffer is local.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let got = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(name.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        got.ok()?;
        let path = String::from_utf16_lossy(&name[..len as usize]);
        path.rsplit('\\').next().map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_in_network_order() {
        assert_eq!(port(0x5000), 80);
        assert_eq!(port(0xBB01), 443);
    }

    /// Read-only: `cargo test -p zeta-win -- --ignored --nocapture print_ports`.
    #[test]
    #[ignore]
    fn print_ports() {
        for listener in listening().unwrap() {
            println!("{listener:?}");
        }
    }
}
