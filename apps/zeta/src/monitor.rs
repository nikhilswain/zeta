// SPDX-License-Identifier: GPL-3.0-or-later
//! The System tab's readings: one a second on a worker thread, with the
//! last minute of each kept for the graphs, so the graphs are full when the
//! island's System tab or the Monitor page opens. Runs while a monitor
//! feature is installed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zeta_core::Feature;
use zeta_ui::island::system::{BatteryInput, DriveInput, GpuInput, History, SystemInput};
use zeta_win::stats::{Reading, Sampler};

const EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub reading: Reading,
    pub cpu: History,
    pub gpu: History,
    pub memory: History,
    pub down: History,
    pub up: History,
    pub disk: History,
    pub battery: History,
}

impl Snapshot {
    fn add(&mut self, reading: Reading) {
        self.cpu.push(reading.cpu);
        self.gpu.push(reading.gpu.unwrap_or(0.0));
        self.memory.push(if reading.memory_total > 0 {
            reading.memory_used as f32 / reading.memory_total as f32
        } else {
            0.0
        });
        self.down.push(reading.down_per_s as f32);
        self.up.push(reading.up_per_s as f32);
        self.disk.push(reading.disk_per_s.unwrap_or(0) as f32);
        self.battery.push(
            reading
                .battery
                .map_or(0.0, |b| f32::from(b.percent) / 100.0),
        );
        self.reading = reading;
    }
}

/// The readings the System tab and the Monitor page show, in this order.
pub const MEASURES: [Feature; 6] = [
    Feature::MonitorCPU,
    Feature::MonitorGPU,
    Feature::MonitorMemory,
    Feature::MonitorNetwork,
    Feature::MonitorDisk,
    Feature::MonitorPower,
];

/// What the cards and lists are made from, keeping only the installed
/// readings (`wanted`, in [`MEASURES`] order).
pub fn input(snapshot: &Snapshot, wanted: [bool; 6]) -> SystemInput {
    let [cpu, gpu, memory, network, disk, power] = wanted;
    let now = &snapshot.reading;
    SystemInput {
        cpu: cpu.then(|| (now.cpu, snapshot.cpu.clone())),
        gpu: (gpu && now.gpu.is_some()).then(|| (now.gpu.unwrap_or(0.0), snapshot.gpu.clone())),
        memory: (memory && now.memory_total > 0)
            .then(|| (now.memory_used, now.memory_total, snapshot.memory.clone())),
        network: network.then(|| {
            (
                now.down_per_s,
                now.up_per_s,
                snapshot.down.clone(),
                snapshot.up.clone(),
            )
        }),
        disk: (disk && now.disk_total > 0).then(|| {
            (
                now.disk_free,
                now.disk_total,
                now.disk_per_s,
                snapshot.disk.clone(),
            )
        }),
        batteries: Vec::new(),
        battery: if power {
            now.battery.map(|b| BatteryInput {
                percent: b.percent,
                charging: b.charging,
                plugged: b.plugged,
                left_s: b.left_s,
                history: snapshot.battery.clone(),
            })
        } else {
            None
        },
        cpu_temp: cpu.then_some(now.cpu_temp).flatten(),
        gpus: if gpu {
            now.gpus
                .iter()
                .map(|chip| GpuInput {
                    name: chip.name.clone(),
                    share: chip.share,
                    temp: chip.temp,
                    fan_rpm: chip.fan_rpm,
                })
                .collect()
        } else {
            Vec::new()
        },
        drives: if disk {
            now.drives
                .iter()
                .map(|drive| DriveInput {
                    root: drive.root.clone(),
                    label: drive.label.clone(),
                    free: drive.free,
                    total: drive.total,
                    system: drive.system,
                    removable: drive.removable,
                })
                .collect()
        } else {
            Vec::new()
        },
    }
}

type Latest = Arc<Mutex<(u64, Snapshot)>>;

/// Dropping it stops the thread.
pub struct Monitor {
    latest: Latest,
    running: Arc<AtomicBool>,
}

impl Monitor {
    pub fn start() -> Self {
        let latest: Latest = Arc::new(Mutex::new((0, Snapshot::default())));
        let running = Arc::new(AtomicBool::new(true));
        let (shared, alive) = (latest.clone(), running.clone());
        let spawned = std::thread::Builder::new()
            .name("zeta-monitor".into())
            .spawn(move || {
                let mut sampler = Sampler::new();
                // The first reading only sets the rates' starting point.
                let _ = sampler.read();
                while alive.load(Ordering::SeqCst) {
                    std::thread::sleep(EVERY);
                    let reading = sampler.read();
                    if let Ok(mut slot) = shared.lock() {
                        slot.1.add(reading);
                        slot.0 += 1;
                    }
                }
            });
        if let Err(err) = spawned {
            elog!("monitor: cannot start: {err}");
        }
        Self { latest, running }
    }

    /// How many readings there have been.
    pub fn count(&self) -> u64 {
        self.latest.lock().map(|slot| slot.0).unwrap_or(0)
    }

    /// The readings, with a counter that moves on each new one.
    pub fn now(&self) -> (u64, Snapshot) {
        self.latest
            .lock()
            .map(|slot| slot.clone())
            .unwrap_or_default()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}
