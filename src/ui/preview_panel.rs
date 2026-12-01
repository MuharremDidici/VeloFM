use crate::model::PreviewData;
use crate::ui::{UiAction, UiContextSnapshot};

/// Renders the dockable right-hand preview pane.
pub fn render_preview_panel(
    _ui: &mut egui::Ui,
    _preview: Option<&PreviewData>,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}

/// Renders the floating Spacebar Quick Look modal.
pub fn render_quick_look_modal(
    _ctx: &egui::Context,
    _preview: Option<&PreviewData>,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
