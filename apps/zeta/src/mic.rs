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
    /// The record, and whether it was there but could not be read: then
    /// what Zeta muted is unknown.
    fn load(path: &Path) -> (Self, bool) {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(saved) => (saved, false),
                Err(_) => (Self::default(), true),
            },
            Err(_) => (Self::default(), false),
        }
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
        let (saved, damaged) = Saved::load(&path);
        let muting = Arc::new(AtomicBool::new(saved.muting));
        let failed = Arc::new(AtomicBool::new(false));
        let (orders, inbox) = mpsc::channel();
        let shared = failed.clone();
        let spawned = std::thread::Builder::new()
            .name("zeta-mic".into())
            .spawn(move || serve(&inbox, saved, damaged, &path, &shared));
        if let Err(err) = spawned {
            elog!("mic: cannot start: {err}");
            failed.store(true, Ordering::SeqCst);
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
        if self.orders.send(muting).is_ok() {
            self.muting.store(muting, Ordering::SeqCst);
        } else {
            // Nothing is holding the mics: never claim they are muted.
            self.muting.store(false, Ordering::SeqCst);
            self.failed.store(true, Ordering::SeqCst);
        }
    }

    pub fn toggle(&self) -> bool {
        let muting = !self.muting();
        self.set(muting);
        muting
    }
}

fn serve(
    inbox: &Receiver<bool>,
    mut saved: Saved,
    mut damaged: bool,
    path: &Path,
    failed: &AtomicBool,
) {
    zeta_win::web::init_thread();
    // A mute carried over from the last run is put back at once.
    let mut asked = saved.muting;
    let mut wait = Duration::ZERO;
    loop {
        let before = saved.clone();
        match inbox.recv_timeout(wait) {
            Ok(muting) => {
                saved.muting = muting;
                asked = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        wait = RECHECK;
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
        let changes = if asked && !saved.muting && damaged {
            // The record was lost: give everything back.
            damaged = false;
            mic::release_all(&inputs)
        } else {
            mic::plan(saved.muting, &inputs, &mut saved.claims)
        };
        asked = false;
        let refused = match mic::apply(&changes) {
            Ok(refused) => refused,
            Err(err) => {
                elog!("mic: {err}");
                changes.iter().map(|(id, _)| id.clone()).collect()
            }
        };
        // A mic that would not unmute stays claimed, to be tried again.
        for (id, mute) in &changes {
            if !mute && refused.contains(id) && !saved.claims.contains(id) {
                saved.claims.push(id.clone());
            }
        }
        let short = !refused.is_empty() || (saved.muting && mic::any_out_of_reach(&inputs));
        failed.store(short, Ordering::SeqCst);
        if saved != before {
            saved.save(path);
        }
    }
}
