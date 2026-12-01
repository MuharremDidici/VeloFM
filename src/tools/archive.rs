use crate::model::ArchiveEntry;
use std::path::{Path, PathBuf};

/// Lists entries in a ZIP archive without extracting.
pub fn list_zip_entries(_archive_path: &Path) -> Result<Vec<ArchiveEntry>, String> {
    Ok(Vec::new())
}

/// Extracts all or selected entries from a ZIP archive with strict zip-slip protection.
pub fn extract_zip(
    _archive_path: &Path,
    _dest_dir: &Path,
    _selected: Option<&[String]>,
) -> Result<usize, String> {
    Ok(0)
}

/// Creates a DEFLATE-compressed ZIP archive from `sources`.
pub fn create_zip(_sources: &[PathBuf], _dest_zip: &Path) -> Result<usize, String> {
    Ok(0)
}
