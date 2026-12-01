use crate::model::FileEntry;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Scans a single directory non-recursively into `FileEntry` records.
pub fn scan_directory(
    _path: &Path,
    _show_hidden: bool,
    _cancel: &AtomicBool,
) -> Result<Vec<FileEntry>, String> {
    Ok(Vec::new())
}
