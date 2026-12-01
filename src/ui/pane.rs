use crate::ui::{PaneState, UiAction, UiContextSnapshot};

/// Renders a single file explorer pane including its tab strip, filter bar, and file view.
pub fn render_pane(
    _ui: &mut egui::Ui,
    _pane: &mut PaneState,
    _is_active: bool,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
