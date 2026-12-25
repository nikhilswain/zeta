mod inputs;
use std::collections::HashMap;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetLastActivePopup, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible,
    },
};

use crate::{Result, monitors, open_windows, processes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    display: isize,
    handle: isize,
    pid: u32,
}

#[derive(Default)]
pub struct FocusHistory {
    last: HashMap<isize, Target>,
}

pub(super) fn monitor(hwnd: HWND) -> isize {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).0 as isize }
}

pub(super) fn display_ids() -> Result<Vec<isize>> {
    let mut displays = monitors()?;
    displays.sort_by(|a, b| {
        a.work
            .x
            .total_cmp(&b.work.x)
            .then_with(|| b.work.max_y().total_cmp(&a.work.max_y()))
    });
    Ok(displays.iter().map(|m| m.handle).collect())
}

fn foreground() -> Option<Target> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    Some(Target {
        display: monitor(hwnd),
        handle: hwnd.0 as isize,
        pid,
    })
}

fn excluded(program: &str, list: &str) -> bool {
    list.split([',', ';'])
        .map(str::trim)
        .any(|s| !s.is_empty() && s.eq_ignore_ascii_case(program))
}

fn program(pid: u32) -> String {
    processes::path_of(pid)
        .and_then(|p| p.rsplit('\\').next().map(str::to_ascii_lowercase))
        .unwrap_or_default()
}

impl FocusHistory {
    pub fn observe(&mut self, remember: bool) {
        if !remember {
            self.last.clear();
        } else if let Some(win) = foreground()
            && win.pid != std::process::id()
            && win.display != 0
            && self.last.get(&win.display) != Some(&win)
            && unsafe { !IsIconic(HWND(win.handle as _)).as_bool() }
        {
            self.last.insert(win.display, win);
        }
    }

    fn choose(
        &self,
        displays: &[isize],
        current: isize,
        direct: Option<usize>,
        windows: &[Target],
    ) -> Option<Target> {
        let on = |id| {
            let mut available = windows.iter().filter(|w| w.display == id);
            self.last
                .get(&id)
                .filter(|w| windows.contains(w))
                .or_else(|| available.next())
                .copied()
        };
        if let Some(index) = direct {
            return on(*displays.get(index)?);
        }
        let index = displays.iter().position(|&m| m == current)?;
        (1..displays.len()).find_map(|offset| on(displays[(index + offset) % displays.len()]))
    }

    pub fn switch(
        &mut self,
        direct: Option<usize>,
        remember: bool,
        exclusions: &str,
    ) -> Result<Option<Activated>> {
        let Some(source) = foreground() else {
            return Ok(None);
        };
        if !exclusions.trim().is_empty() && excluded(&program(source.pid), exclusions) {
            return Ok(None);
        }
        self.observe(remember);
        let ids = display_ids()?;
        self.last.retain(|id, _| ids.contains(id));
        let windows = open_windows::list_without_paths()
            .into_iter()
            .filter_map(|w| {
                let hwnd = HWND(w.handle as _);
                if unsafe { IsIconic(hwnd).as_bool() } {
                    return None;
                }
                let display = monitor(hwnd);
                if display == 0
                    || (!exclusions.trim().is_empty() && excluded(&program(w.pid), exclusions))
                {
                    return None;
                }
                Some(Target {
                    display,
                    handle: w.handle,
                    pid: w.pid,
                })
            })
            .collect::<Vec<_>>();
        let Some(target) = self.choose(&ids, source.display, direct, &windows) else {
            return Ok(None);
        };
        let hwnd = HWND(target.handle as _);
        if source == target || foreground() != Some(source) {
            return Ok(None);
        }
        let popup = unsafe { GetLastActivePopup(hwnd) };
        let modal = unsafe { !IsWindowEnabled(hwnd).as_bool() };
        let dest = if modal {
            if popup == hwnd
                || !unsafe { IsWindowVisible(popup).as_bool() && IsWindowEnabled(popup).as_bool() }
                || monitor(popup) != target.display
            {
                return Ok(None);
            }
            popup
        } else {
            hwnd
        };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(dest, Some(&mut pid));
        }
        if pid != target.pid || unsafe { IsIconic(dest).as_bool() } {
            return Ok(None);
        }
        open_windows::activate(dest.0 as isize)?;
        if modal {
            return Ok(None);
        }
        Ok(Some(Activated { source, target }))
    }
}

pub struct Activated {
    source: Target,
    target: Target,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(display: isize, handle: isize) -> Target {
        Target {
            display,
            handle,
            pid: 42,
        }
    }

    #[test]
    fn cycles_in_screen_order_skipping_empty_displays() {
        let h = FocusHistory::default();
        let windows = [win(3, 5), win(1, 9)];
        assert_eq!(h.choose(&[1, 2, 3], 1, None, &windows), Some(windows[0]));
        assert_eq!(h.choose(&[1, 2, 3], 3, None, &windows), Some(windows[1]));
        assert_eq!(h.choose(&[1], 1, None, &windows), None);
        assert_eq!(h.choose(&[1, 2, 3], 1, Some(1), &windows), None);
        assert_eq!(h.choose(&[1, 2, 3], 1, Some(2), &windows), Some(windows[0]));
        assert_eq!(h.choose(&[1, 2], 1, Some(2), &windows), None);
    }

    #[test]
    fn remembers_only_a_live_window_on_the_same_monitor() {
        let mut h = FocusHistory::default();
        let front = win(2, 1);
        let last = win(2, 2);
        h.last.insert(2, last);
        assert_eq!(h.choose(&[1, 2], 1, None, &[front, last]), Some(last));
        for changed in [win(1, 2), Target { pid: 9, ..last }] {
            assert_eq!(h.choose(&[1, 2], 1, None, &[front, changed]), Some(front));
        }
        h.observe(false);
        assert_eq!(h.choose(&[1, 2], 1, None, &[front, last]), Some(front));
    }

    #[test]
    fn exclusions_are_whole_executable_names() {
        assert!(excluded("game.exe", "foo.exe, Game.EXE ; test.exe"));
        assert!(!excluded("endgame.exe", "game.exe"));
        assert!(!excluded("", ""));
    }
}
