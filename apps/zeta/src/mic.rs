// SPDX-License-Identifier: GPL-3.0-or-later
//! Mic mute: holds every microphone muted on a worker thread, checking
//! every few seconds for mics plugged in meanwhile. What Zeta muted is kept
//! in mic.json so a restart still gives back exactly those.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zeta_win::mic;

const RECHECK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    muting: bool,
    /// The mics Zeta muted and will give back.
    claims: Vec<String>,
}

impl Saved {
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) {
        let write = || -> std::io::Result<()> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let temporary = path.with_extension("json.tmp");
            std::fs::write(&temporary, serde_json::to_vec(self)?)?;
            std::fs::rename(&temporary, path)
        };
        if let Err(err) = write() {
            elog!("mic: cannot save {}: {err}", path.display());
        }
    }
}

/// Dropping it stops the thread; the mics stay as they are.
pub struct MicMute {
    orders: Sender<bool>,
    muting: Arc<AtomicBool>,
    /// The last change a mic refused.
    failed: Arc<AtomicBool>,
}

impl MicMute {
    pub fn start(path: PathBuf) -> Self {
        let saved = Saved::load(&path);
        let muting = Arc::new(AtomicBool::new(saved.muting));
        let failed = Arc::new(AtomicBool::new(false));
        let (orders, inbox) = mpsc::channel();
        let shared = failed.clone();
        let spawned = std::thread::Builder::new()
            .name("zeta-mic".into())
            .spawn(move || serve(&inbox, saved, &path, &shared));
        if let Err(err) = spawned {
            elog!("mic: cannot start: {err}");
        }
        Self {
            orders,
            muting,
            failed,
        }
    }

    pub fn muting(&self) -> bool {
        self.muting.load(Ordering::SeqCst)
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    pub fn set(&self, muting: bool) {
        self.muting.store(muting, Ordering::SeqCst);
        let _ = self.orders.send(muting);
    }

    pub fn toggle(&self) -> bool {
        let muting = !self.muting();
        self.set(muting);
        muting
    }
}

fn serve(inbox: &Receiver<bool>, mut saved: Saved, path: &Path, failed: &AtomicBool) {
    zeta_win::web::init_thread();
    let mut asked = false;
    loop {
        let before = saved.clone();
        match inbox.recv_timeout(RECHECK) {
            Ok(muting) => {
                saved.muting = muting;
                asked = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Nothing held and nothing asked: leave the mics alone.
        if !asked && !saved.muting && saved.claims.is_empty() {
            continue;
        }
        let Ok(inputs) = mic::inputs() else {
            if saved != before {
                saved.save(path);
            }
            continue;
        };
        let changes = if asked && !saved.muting && saved.claims.is_empty() {
            // Unmute with no record of what was muted: give everything back.
            mic::release_all(&inputs)
        } else {
            mic::plan(saved.muting, &inputs, &mut saved.claims)
        };
        asked = false;
        match mic::apply(&changes) {
            Ok(took) => failed.store(!took, Ordering::SeqCst),
            Err(err) => {
                elog!("mic: {err}");
                failed.store(true, Ordering::SeqCst);
            }
        }
        if saved != before {
            saved.save(path);
        }
    }
}
