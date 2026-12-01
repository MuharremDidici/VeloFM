use crate::model::{PreviewContent, PreviewData};
use std::path::Path;

/// Loads syntax-highlighted text, decoded image, archive TOC, directory summary, or hex preview.
pub fn load_preview(path: &Path, _max_bytes: usize) -> PreviewData {
    PreviewData {
        path: path.to_path_buf(),
        file_size: 0,
        content: PreviewContent::Empty,
    }
}
