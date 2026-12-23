use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use zeta_win::devices::{Device, present};

#[derive(Default)]
pub(super) struct Scan {
    pub devices: Vec<Device>,
    finished: Option<Instant>,
    pending: Option<Receiver<Vec<Device>>>,
}

impl Scan {
    pub fn ready(&self) -> bool {
        self.finished.is_some()
    }
    pub fn refresh(&mut self) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(list) => self.devices = list,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {}
            }
            self.finished = Some(Instant::now());
            self.pending = None;
        }
        if self
            .finished
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        let (send, receive) = mpsc::channel();
        if std::thread::Builder::new()
            .name("device-levels".into())
            .spawn(move || {
                let _ = send.send(present());
            })
            .is_ok()
        {
            self.pending = Some(receive);
        }
    }
}
