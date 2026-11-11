// SPDX-License-Identifier: GPL-3.0-or-later
//! Running processes for Kill process: the list (names, parents, processor
//! time, memory; query-only), asking one to close its windows, and ending
//! one. Never elevates: a process Windows will not let us end says so.

use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    WM_CLOSE,
};

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// The file name ("chrome.exe").
    pub name: String,
    /// The full path, when Windows will tell us.
    pub path: Option<String>,
    /// Processor time used so far, in 100 ns units; 0 when unknown.
    pub cpu_time: u64,
    /// Working set in bytes; 0 when unknown.
    pub memory: u64,
}

/// Every running process.
pub fn list() -> Result<Vec<Process>> {
    // SAFETY: a snapshot handle, walked and then closed; entries are local.
    let entries = unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut out = Vec::new();
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            out.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                String::from_utf16_lossy(&entry.szExeFile[..len]),
            ));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        out
    };
    Ok(entries
        .into_iter()
        .map(|(pid, parent, name)| {
            let (path, cpu_time, memory) = details(pid);
            Process {
                pid,
                parent,
                name,
                path,
                cpu_time,
                memory,
            }
        })
        .collect())
}

/// The full path of `pid`'s program, when Windows will say.
pub fn path_of(pid: u32) -> Option<String> {
    details(pid).0
}

fn details(pid: u32) -> (Option<String>, u64, u64) {
    if pid == 0 {
        return (None, 0, 0);
    }
    // SAFETY: a query-only handle, closed once; every buffer is local.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (None, 0, 0);
        };
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let path = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(name.as_mut_ptr()),
            &mut len,
        )
        .ok()
        .map(|()| String::from_utf16_lossy(&name[..len as usize]));
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        let cpu_time =
            if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
                let ticks = |t: windows::Win32::Foundation::FILETIME| {
                    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
                };
                ticks(kernel) + ticks(user)
            } else {
                0
            };
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let memory = if K32GetProcessMemoryInfo(handle, &mut counters, counters.cb).as_bool() {
            counters.WorkingSetSize as u64
        } else {
            0
        };
        let _ = CloseHandle(handle);
        (path, cpu_time, memory)
    }
}

/// Ask `pid` to close the way its window's close button would: `WM_CLOSE`
/// to each of its visible top-level windows. How many were asked; 0 means
/// it has no window to ask through.
pub fn close(pid: u32) -> usize {
    struct Search {
        pid: u32,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Search below, alive for the whole walk.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let mut owner = 0u32;
        // SAFETY: plain queries on a window handle Windows just gave us.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            let top = GetWindow(hwnd, GW_OWNER).is_err();
            if owner == search.pid && top && IsWindowVisible(hwnd).as_bool() {
                search.found.push(hwnd);
            }
        }
        BOOL(1)
    }
    let mut search = Search {
        pid,
        found: Vec::new(),
    };
    // SAFETY: the callback only reads windows and writes `search`.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut Search as isize));
        for hwnd in &search.found {
            let _ = PostMessageW(*hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    search.found.len()
}

/// End `pid` at once. Refused for an elevated or protected process.
pub fn terminate(pid: u32) -> Result<()> {
    if pid == std::process::id() {
        return Err(Error::Unavailable("ending Zeta itself"));
    }
    // SAFETY: a terminate-only handle, used once and closed.
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid)?;
        let ended = TerminateProcess(handle, 1);
        let _ = CloseHandle(handle);
        ended?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_this_process_with_its_name() {
        let me = std::process::id();
        let list = list().unwrap();
        let mine = list.iter().find(|p| p.pid == me).expect("own process");
        assert!(mine.name.to_lowercase().ends_with(".exe"));
        assert!(mine.memory > 0);
    }

    /// Ends only a process this test started itself.
    #[test]
    fn a_process_we_started_can_be_ended() {
        use std::os::windows::process::CommandExt;
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        assert_eq!(close(child.id()), 0, "ping has no window to close");
        terminate(child.id()).unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(1));
        assert!(terminate(std::process::id()).is_err());
    }
}
