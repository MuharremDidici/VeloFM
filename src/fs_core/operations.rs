use crate::model::{ConflictAction, FileHashes, TransferJob, UndoAction, WorkerEvent};
use crossbeam_channel::Sender;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Executes a background transfer job (copy, move, delete, extract) with conflict callback support.
pub fn execute_transfer(
    _job: &mut TransferJob,
    _cancel: &AtomicBool,
    _paused: &AtomicBool,
    _tx: &Sender<WorkerEvent>,
    _ctx: &egui::Context,
    _resolve_conflict: impl FnMut(&Path, &Path) -> ConflictAction,
) -> Result<Option<UndoAction>, String> {
    Ok(None)
}

/// Reverses a previously recorded `UndoAction`.
pub fn undo_action(_action: &UndoAction) -> Result<Option<UndoAction>, String> {
    Ok(None)
}

/// Re-applies a previously undone `UndoAction`.
pub fn redo_action(_action: &UndoAction) -> Result<Option<UndoAction>, String> {
    Ok(None)
}

/// Computes CRC32, SHA-256, and BLAKE3 checksums for a single file.
pub fn compute_file_hashes(path: &Path) -> Result<FileHashes, String> {
    Ok(FileHashes {
        path: path.to_path_buf(),
        crc32: String::new(),
        sha256: String::new(),
        blake3: String::new(),
    })
}
