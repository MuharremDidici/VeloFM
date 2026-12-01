use crate::model::AppConfig;
use crate::ui::{ActiveModal, UiAction, UiContextSnapshot};

/// Renders active modal dialogs (Properties, ConfirmDelete, NewFolder, Rename, Conflict, Settings, Shortcuts).
pub fn render_modals(
    _ctx: &egui::Context,
    _modal: &mut Option<ActiveModal>,
    _config: &AppConfig,
    _snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    Vec::new()
}
