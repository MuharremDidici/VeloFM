use crate::model::DriveInfo;
use crate::ui::{PaneState, UiAction, UiContextSnapshot};

/// Renders the bottom status bar (item counts, selection summary, free space, transfer pill, terminal toggle).
pub fn render_status_bar(
    _ui: &mut egui::Ui,
    _active_pane: &PaneState,
    _drives: &[DriveInfo],
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
