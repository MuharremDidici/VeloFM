use crate::ui::{PaneState, UiAction, UiContextSnapshot};

/// Renders the top navigation, breadcrumb/address bar, and action toolbar.
pub fn render_toolbar(
    _ui: &mut egui::Ui,
    _active_pane: &mut PaneState,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
