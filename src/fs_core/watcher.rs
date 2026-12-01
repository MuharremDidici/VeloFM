use crate::model::WorkerEvent;
use crossbeam_channel::Sender;
use std::path::Path;

/// Watches active pane directories for external filesystem changes via `notify`.
pub struct DirectoryWatcher;

impl DirectoryWatcher {
    pub fn new(_tx: Sender<WorkerEvent>, _ctx: egui::Context) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn watch(&mut self, _pane_id: usize, _path: &Path) -> Result<(), String> {
        Ok(())
    }

    pub fn unwatch_pane(&mut self, _pane_id: usize) {}
}
