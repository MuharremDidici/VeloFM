pub mod git_status;
pub mod operations;
pub mod scanner;
pub mod watcher;

use crate::model::{WorkerEvent, WorkerRequest};
use crossbeam_channel::{unbounded, Receiver, Sender};

/// Bidirectional channel handle connecting the UI thread to background workers.
pub struct WorkerHandle {
    pub tx: Sender<WorkerRequest>,
    pub rx: Receiver<WorkerEvent>,
}

/// Spawns the background FS, transfer, search, and compute actor runtime.
pub fn spawn_worker_runtime(_ctx: egui::Context) -> WorkerHandle {
    let (req_tx, _req_rx) = unbounded::<WorkerRequest>();
    let (_ev_tx, ev_rx) = unbounded::<WorkerEvent>();
    WorkerHandle {
        tx: req_tx,
        rx: ev_rx,
    }
}
