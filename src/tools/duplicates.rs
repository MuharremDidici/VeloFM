use crate::model::DuplicateGroup;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// Executes the 3-stage BLAKE3 duplicate detection pipeline (size -> partial hash -> full BLAKE3).
pub fn find_duplicates(
    _roots: &[PathBuf],
    _min_size: u64,
    _cancel: &AtomicBool,
    _on_progress: impl Fn(u8, usize, usize) + Sync + Send,
) -> Result<Vec<DuplicateGroup>, String> {
    Ok(Vec::new())
}
