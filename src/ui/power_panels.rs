use crate::ui::{PaneState, PowerToolState, UiAction, UiContextSnapshot};

/// Renders the active power-user overlay or panel (Treemap, Batch Rename, Deep Search, Duplicates, Archive, Dir Diff).
pub fn render_active_tool_panel(
    _ctx: &egui::Context,
    _tools: &mut PowerToolState,
    _left_pane: &PaneState,
    _right_pane: &PaneState,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
