use crate::ui::{TerminalDrawerState, UiAction, UiContextSnapshot};
use std::path::Path;

/// Renders the collapsible Quick PowerShell bottom drawer.
pub fn render_terminal_drawer(
    _ui: &mut egui::Ui,
    _cwd: &Path,
    _state: &mut TerminalDrawerState,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
