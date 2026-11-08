// SPDX-License-Identifier: GPL-3.0-or-later
//! The System tab's readings: one a second on a worker thread, with the
//! last minute of each kept for the graphs, so the graphs are full when the
//! tab opens. Runs while a monitor feature is installed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zeta_ui::island::system::History;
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
