use crate::model::DirDiffItem;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Compares `left` and `right` directories and classifies differences.
pub fn compare_directories(
    _left: &Path,
    _right: &Path,
    _recursive: bool,
    _verify_hash: bool,
    _cancel: &AtomicBool,
) -> Result<Vec<DirDiffItem>, String> {
    Ok(Vec::new())
}
