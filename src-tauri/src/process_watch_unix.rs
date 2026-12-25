//! Reap native emulator processes and retain their status for session logs.
use std::process::Child;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

pub struct Launched {
    pub pid: u32,
    pub process: Option<Watched>,
}

pub struct Watched {
    pub pid: u32,
    pub created: u64,
    started: SystemTime,
    status: Arc<OnceLock<Option<u32>>>,
}

impl Launched {
    pub fn from_child(child: &Child) -> Self {
        Self {
            pid: child.id(),
            process: None,
        }
    }

    pub fn track(mut child: Child) -> Self {
        let pid = child.id();
        let status = Arc::new(OnceLock::new());
        let watched = Watched {
            pid,
            started: SystemTime::now(),
            created: 0,
            status: status.clone(),
        };
        std::thread::spawn(move || {
            use std::os::unix::process::ExitStatusExt;
            let ended = child
                .wait()
                .ok()
                .and_then(|s| s.code().or_else(|| s.signal().map(|n| 128 + n)));
            let _ = status.set(ended.map(|n| n as u32));
        });
        Self {
            pid,
            process: Some(watched),
        }
    }
}

impl Watched {
    pub fn running(&self) -> bool {
        self.status.get().is_none()
    }
    pub fn exit_code(&self) -> Option<u32> {
        self.status.get().copied().flatten()
    }
    pub fn started(&self) -> SystemTime {
        self.started
    }
}
