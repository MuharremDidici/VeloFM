use crate::ui::{TabState, UiAction, UiContextSnapshot};

/// Renders virtualized Details, Grid, or CompactList file views for a tab.
pub fn render_file_view(
    _ui: &mut egui::Ui,
    _pane_id: usize,
    _tab: &mut TabState,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
