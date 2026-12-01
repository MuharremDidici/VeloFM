use crate::model::{DriveInfo, WorkspaceSnapshot};
use crate::ui::{UiAction, UiContextSnapshot};
use std::path::PathBuf;

/// Renders the left navigation sidebar (Known Folders, Pinned, Drives, Tags, Workspaces).
pub fn render_sidebar(
    _ui: &mut egui::Ui,
    _known_folders: &[(String, PathBuf)],
    _drives: &[DriveInfo],
    _pinned: &[crate::model::PinnedItem],
    _workspaces: &[WorkspaceSnapshot],
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
