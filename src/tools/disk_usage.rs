use crate::model::{DiskNode, TreemapRect};
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Recursively aggregates disk usage into a hierarchical `DiskNode` tree.
pub fn scan_disk_tree(root: &Path, _cancel: &AtomicBool) -> Result<DiskNode, String> {
    Ok(DiskNode {
        name: root
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string()),
        path: root.to_path_buf(),
        size: 0,
        file_count: 0,
        is_dir: true,
        children: Vec::new(),
    })
}

/// Computes a squarified treemap layout for `node.children` inside `(0, 0, width, height)`.
pub fn compute_squarified_treemap(
    _node: &DiskNode,
    _width: f32,
    _height: f32,
) -> Vec<TreemapRect> {
    Vec::new()
}
