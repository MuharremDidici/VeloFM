use crate::model::FileEntry;
use crate::ui::theme::ThemePalette;
use egui::Color32;

/// Returns a crisp icon badge label and semantic accent color for a `FileEntry`.
pub fn entry_badge(entry: &FileEntry, palette: &ThemePalette) -> (&'static str, Color32) {
    if entry.is_dir() {
        return ("[DIR]", palette.accent);
    }
    match entry.extension.to_ascii_lowercase().as_str() {
        "rs" | "toml" | "py" | "js" | "ts" | "tsx" | "c" | "cpp" | "h" | "go" | "java" => {
            ("[CODE]", palette.info)
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => {
            ("[IMG]", palette.success)
        }
        "zip" | "7z" | "rar" | "tar" | "gz" => ("[ZIP]", palette.warning),
        "exe" | "msi" | "bat" | "ps1" | "cmd" => ("[EXE]", palette.error),
        "md" | "txt" | "pdf" | "docx" | "json" | "yaml" | "yml" => {
            ("[DOC]", palette.text_secondary)
        }
        _ => ("[FILE]", palette.text_muted),
    }
}
