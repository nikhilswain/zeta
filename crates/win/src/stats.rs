// SPDX-License-Identifier: GPL-3.0-or-later
//! How busy the machine is: processor, graphics, memory, network, disk and
//! battery, as Task Manager reads them. Everything here only reads.
//!
//! Rates need two readings: a [`Sampler`] keeps the last one and turns the
//! next into per-second figures.

use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue,
    PdhOpenQueryW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{HSTRING, PCWSTR};

/// One reading, rates per second since the one before.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// 0..1 of all processors.
    pub cpu: f32,
    /// 0..1 of the busiest graphics engine kind (3D, video...); None when
    /// Windows does not count it.
    pub gpu: Option<f32>,
    pub memory_used: u64,
    pub memory_total: u64,
    pub down_per_s: u64,
    pub up_per_s: u64,
    /// Bytes read and written per second, all disks.
    pub disk_per_s: Option<u64>,
    /// The system drive.
    pub disk_free: u64,
    pub disk_total: u64,
    pub battery: Option<Battery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    /// Plugged in, charging or not.
    pub plugged: bool,
    /// Seconds left on battery, when Windows has worked it out.
    pub left_s: Option<u32>,
}

struct Counters {
    query: isize,
    disk: isize,
    gpu: isize,
}

/// Keeps the last reading's counters. Owned by one thread.
pub struct Sampler {
    cpu: Option<(u64, u64)>,
    /// Each adapter's byte counts by its id, and when they were read.
    net: Option<(Vec<Adapter>, Instant)>,
    counters: Option<Counters>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            cpu: None,
            net: None,
            counters: open_counters(),
        }
    }

    pub fn read(&mut self) -> Reading {
        let (memory_used, memory_total) = memory().unwrap_or((0, 0));
        let (disk_free, disk_total) = system_drive().unwrap_or((0, 0));
        let (down_per_s, up_per_s) = self.network();
        let (disk_per_s, gpu) = self.performance();
        Reading {
            cpu: self.cpu(),
            gpu,
            memory_used,
            memory_total,
            down_per_s,
            up_per_s,
            disk_per_s,
            disk_free,
            disk_total,
            battery: battery(),
        }
    }

    fn cpu(&mut self) -> f32 {
        let (mut idle, mut kernel, mut user) = Default::default();
        // SAFETY: three out-parameters on the stack.
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0.0;
        }
        let total = ticks(kernel) + ticks(user);
        let idle = ticks(idle);
        match self.cpu.replace((total, idle)) {
            Some((last_total, last_idle)) => {
                busy_share(total - last_total.min(total), idle - last_idle.min(idle))
            }
            None => 0.0,
        }
    }

    fn network(&mut self) -> (u64, u64) {
        let Some(adapters) = network_adapters() else {
            return (0, 0);
        };
        let now = Instant::now();
        match self.net.replace((adapters.clone(), now)) {
            Some((last, at)) => {
                let secs = now.duration_since(at).as_secs_f64();
                network_rates(&last, &adapters, secs)
            }
            None => (0, 0),
        }
    }

    fn performance(&mut self) -> (Option<u64>, Option<f32>) {
        let Some(counters) = &self.counters else {
            return (None, None);
        };
        // SAFETY: the query and counters were opened by `open_counters` and
        // live until drop; the item buffer is sized as PDH asks.
        unsafe {
            if PdhCollectQueryData(counters.query) != 0 {
                return (None, None);
            }
            let mut value = Default::default();
            let disk =
                (PdhGetFormattedCounterValue(counters.disk, PDH_FMT_DOUBLE, None, &mut value) == 0)
                    .then(|| value.Anonymous.doubleValue.max(0.0) as u64);
            (disk, gpu_share(counters.gpu))
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        if let Some(counters) = self.counters.take() {
            // SAFETY: closing the query we opened.
            unsafe {
                let _ = PdhCloseQuery(counters.query);
            }
        }
    }
}

fn open_counters() -> Option<Counters> {
    // SAFETY: PDH fills the handles; the query is closed on drop.
    unsafe {
        let mut query = 0isize;
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
            return None;
        }
        let add = |path: &str| {
            let mut counter = 0isize;
            let path = HSTRING::from(path);
            (PdhAddEnglishCounterW(query, &path, 0, &mut counter) == 0).then_some(counter)
        };
        let (Some(disk), gpu) = (
            add("\\PhysicalDisk(_Total)\\Disk Bytes/sec"),
            add("\\GPU Engine(*)\\Utilization Percentage"),
        ) else {
            let _ = PdhCloseQuery(query);
            return None;
        };
        // Rates need a first collection to measure from.
        let _ = PdhCollectQueryData(query);
        Some(Counters {
            query,
            disk,
            gpu: gpu.unwrap_or(0),
        })
    }
}

/// The busiest kind of graphics engine, adding up each kind across apps,
/// as Task Manager's GPU figure does.
unsafe fn gpu_share(counter: isize) -> Option<f32> {
    if counter == 0 {
        return None;
    }
    let mut size = 0u32;
    let mut count = 0u32;
    // SAFETY: first call asks for the size; the second fills a buffer of it.
    unsafe {
        let status =
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if status != PDH_MORE_DATA || size == 0 {
            return None;
        }
        // Apps can start between the two calls; room for a quarter more.
        size += size / 4;
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items))
            != 0
        {
            return None;
        }
        let items = std::slice::from_raw_parts(items, count as usize);
        let named: Vec<(String, f64)> = items
            .iter()
            .map(|item| {
                (
                    item.szName.to_string().unwrap_or_default(),
                    item.FmtValue.Anonymous.doubleValue,
                )
            })
            .collect();
        Some(busiest_engine(&named))
    }
}

/// Instances are named "pid_1234_luid_0x0_0x1_phys_0_eng_0_engtype_3D":
/// add up each engine kind on each graphics card, then take the busiest.
pub fn busiest_engine(instances: &[(String, f64)]) -> f32 {
    let mut kinds: Vec<(String, f64)> = Vec::new();
    for (name, value) in instances {
        let card = name
            .split_once("luid_")
            .and_then(|(_, rest)| rest.split_once("_eng_"))
            .map_or("", |(card, _)| card);
        let engine = name.rsplit("engtype_").next().unwrap_or("");
        let kind = format!("{card}/{engine}");
        match kinds.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, sum)) => *sum += value.max(0.0),
            None => kinds.push((kind, value.max(0.0))),
        }
    }
    let busiest = kinds.iter().map(|(_, sum)| *sum).fold(0.0, f64::max);
    (busiest / 100.0).clamp(0.0, 1.0) as f32
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Kernel time includes idle time.
pub fn busy_share(total: u64, idle: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (total.saturating_sub(idle) as f64 / total as f64).clamp(0.0, 1.0) as f32
}

/// Per second between two byte counts; a counter that went back (an
/// adapter reset) counts as nothing.
pub fn rate(before: u64, after: u64, secs: f64) -> u64 {
    if secs <= 0.0 || after < before {
        return 0;
    }
    ((after - before) as f64 / secs) as u64
}

fn memory() -> Option<(u64, u64)> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized struct on the stack.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some((
        status.ullTotalPhys.saturating_sub(status.ullAvailPhys),
        status.ullTotalPhys,
    ))
}

fn system_drive() -> Option<(u64, u64)> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let root = HSTRING::from(format!("{drive}\\"));
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: out-parameters on the stack.
    unsafe { GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)) }.ok()?;
    Some((free, total))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adapter {
    pub id: u64,
    pub down: u64,
    pub up: u64,
}

/// Per second over the adapters seen both times: one that has just come up
/// brings its whole history, so it only counts from its next reading.
pub fn network_rates(before: &[Adapter], after: &[Adapter], secs: f64) -> (u64, u64) {
    let (mut down, mut up) = (0, 0);
    for now in after {
        if let Some(then) = before.iter().find(|then| then.id == now.id) {
            down += rate(then.down, now.down, secs);
            up += rate(then.up, now.up, secs);
        }
    }
    (down, up)
}

/// Byte counts so far of the adapters that are up and real (not loopback
/// or the virtual ones a VPN or Hyper-V adds).
fn network_adapters() -> Option<Vec<Adapter>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: Windows allocates the table; it is freed below.
    unsafe {
        GetIfTable2(&mut table).ok().ok()?;
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let adapters = rows
            .iter()
            .filter(|row| {
                let hardware = row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
                hardware && row.OperStatus == IfOperStatusUp
            })
            .map(|row| Adapter {
                id: row.InterfaceLuid.Value,
                down: row.InOctets,
                up: row.OutOctets,
            })
            .collect();
        FreeMibTable(table.cast());
        Some(adapters)
    }
}

fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a struct on the stack.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // 128: no battery; 255: unknown.
    if status.BatteryFlag & 128 != 0 || status.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: status.BatteryLifePercent,
        charging: status.BatteryFlag & 8 != 0,
        plugged: status.ACLineStatus == 1,
        left_s: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_share_leaves_out_idle_time() {
        assert_eq!(busy_share(1000, 750), 0.25);
        assert_eq!(busy_share(0, 0), 0.0);
        assert_eq!(busy_share(100, 200), 0.0);
    }

    #[test]
    fn rates_survive_counter_resets() {
        assert_eq!(rate(1_000, 3_000, 2.0), 1_000);
        assert_eq!(rate(5_000, 10, 1.0), 0);
        assert_eq!(rate(0, 10, 0.0), 0);
    }

    #[test]
    fn an_adapter_coming_up_does_not_spike() {
        let wifi = |down, up| Adapter { id: 7, down, up };
        let dock = Adapter {
            id: 9,
            down: 40 << 30,
            up: 1 << 30,
        };
        assert_eq!(
            network_rates(&[wifi(100, 50)], &[wifi(300, 150), dock], 1.0),
            (200, 100)
        );
        assert_eq!(
            network_rates(&[wifi(100, 50), dock], &[wifi(100, 50)], 1.0),
            (0, 0)
        );
    }

    #[test]
    fn graphics_cards_are_not_added_together() {
        let instances = [
            (
                "pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(),
                40.0,
            ),
            (
                "pid_2_luid_0x0_0x2_phys_0_eng_0_engtype_3D".to_string(),
                70.0,
            ),
        ];
        assert!((busiest_engine(&instances) - 0.70).abs() < 1e-6);
    }

    #[test]
    fn graphics_is_its_busiest_engine_kind() {
        let instances = [
            ("pid_1_luid_0x0_phys_0_eng_0_engtype_3D".to_string(), 30.0),
            ("pid_2_luid_0x0_phys_0_eng_0_engtype_3D".to_string(), 25.0),
            (
                "pid_2_luid_0x0_phys_0_eng_3_engtype_VideoDecode".to_string(),
                40.0,
            ),
        ];
        assert!((busiest_engine(&instances) - 0.55).abs() < 1e-6);
        assert_eq!(busiest_engine(&[]), 0.0);
    }

    /// Read-only: two readings of this machine.
    #[test]
    fn this_machine_can_be_read() {
        let mut sampler = Sampler::new();
        let _ = sampler.read();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let reading = sampler.read();
        assert!((0.0..=1.0).contains(&reading.cpu));
        assert!(reading.memory_total > 0 && reading.memory_used <= reading.memory_total);
        assert!(reading.disk_total > 0 && reading.disk_free <= reading.disk_total);
    }
}
