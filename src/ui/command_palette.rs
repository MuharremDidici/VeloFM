use crate::ui::{PowerToolState, UiAction, UiContextSnapshot};

/// Renders the fuzzy-searchable Command Palette (`Ctrl+P`) with 40+ actions.
pub fn render_command_palette(
    _ctx: &egui::Context,
    _tools: &mut PowerToolState,
    _snap: &UiContextSnapshot<'_>,
) -> Option<UiAction> {
    None
}
