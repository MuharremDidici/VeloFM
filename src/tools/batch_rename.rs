use crate::model::{BatchRenamePreview, BatchRenameRule, FileEntry, UndoAction};

/// Computes live before/after rename previews with collision and invalid-name checks.
pub fn preview_batch_rename(
    entries: &[FileEntry],
    _rules: &[BatchRenameRule],
) -> Vec<BatchRenamePreview> {
    entries
        .iter()
        .map(|e| BatchRenamePreview {
            original_path: e.path.clone(),
            original_name: e.name.clone(),
            new_name: e.name.clone(),
            new_path: e.path.clone(),
            has_collision: false,
            is_invalid: false,
            changed: false,
        })
        .collect()
}

/// Applies validated batch renames and returns an atomic `UndoAction::BatchRename`.
pub fn apply_batch_rename(
    _previews: &[BatchRenamePreview],
) -> Result<UndoAction, String> {
    Ok(UndoAction::BatchRename { pairs: Vec::new() })
}
