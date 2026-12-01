use crate::model::{DriveKind, FileEntry, GitFileStatus, TagColor};
use crate::ui::theme::ThemePalette;
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, Vec2};

/// Semantic file category used for vector icon rendering and badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileCategory {
    Folder,
    Code,
    Image,
    Archive,
    Audio,
    Video,
    Doc,
    Exe,
    Binary,
}

pub fn classify_entry(entry: &FileEntry) -> FileCategory {
    if entry.is_dir() {
        return FileCategory::Folder;
    }
    match entry.extension.to_ascii_lowercase().as_str() {
        "rs" | "toml" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "cc" | "h" | "hpp"
        | "go" | "java" | "cs" | "rb" | "php" | "html" | "css" | "scss" | "sql" | "sh" | "lua"
        | "zig" | "kt" | "swift" => FileCategory::Code,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "tiff" | "tif"
        | "avif" | "heic" => FileCategory::Image,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" => FileCategory::Archive,
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" | "opus" | "wma" => FileCategory::Audio,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" => FileCategory::Video,
        "md" | "txt" | "pdf" | "doc" | "docx" | "rtf" | "odt" | "json" | "yaml" | "yml"
        | "xml" | "csv" | "ini" | "cfg" | "conf" | "log" => FileCategory::Doc,
        "exe" | "msi" | "bat" | "ps1" | "cmd" | "com" | "appx" | "msix" => FileCategory::Exe,
        _ => FileCategory::Binary,
    }
}

/// Returns a crisp icon badge label and semantic accent color for a `FileEntry`.
pub fn entry_badge(entry: &FileEntry, palette: &ThemePalette) -> (&'static str, Color32) {
    match classify_entry(entry) {
        FileCategory::Folder => ("[DIR]", palette.accent),
        FileCategory::Code => ("[CODE]", palette.info),
        FileCategory::Image => ("[IMG]", palette.success),
        FileCategory::Archive => ("[ZIP]", palette.warning),
        FileCategory::Audio => ("[AUD]", Color32::from_rgb(0xBC, 0x8C, 0xFF)),
        FileCategory::Video => ("[VID]", Color32::from_rgb(0xFB, 0x8F, 0x44)),
        FileCategory::Doc => ("[DOC]", palette.text_secondary),
        FileCategory::Exe => ("[EXE]", palette.error),
        FileCategory::Binary => ("[BIN]", palette.text_muted),
    }
}

/// Returns git badge string (`M`, `A`, `?`, `D`, `!`, `R`, `I`) and semantic color.
pub fn git_badge(status: GitFileStatus, palette: &ThemePalette) -> (&'static str, Color32) {
    (status.badge(), palette.git_color(status))
}

/// Paints a crisp vector icon for any `FileEntry` inside `rect`.
pub fn paint_entry_icon(
    painter: &Painter,
    rect: Rect,
    entry: &FileEntry,
    palette: &ThemePalette,
) {
    let cat = classify_entry(entry);
    let alpha = if entry.is_hidden() { 155 } else { 255 };
    if cat == FileCategory::Folder {
        let base = Color32::from_rgb(0xE8, 0xB3, 0x49);
        let front = Color32::from_rgb(0xF5, 0xC8, 0x62);
        paint_folder_shape(painter, rect, with_alpha(base, alpha), with_alpha(front, alpha), palette.border);
    } else {
        let (_, color) = entry_badge(entry, palette);
        paint_file_shape(painter, rect, cat, with_alpha(color, alpha), palette);
    }

    if entry.kind.is_symlink() {
        let badge_size = (rect.width() * 0.42).max(6.0);
        let badge_rect = Rect::from_min_size(
            Pos2::new(rect.left(), rect.bottom() - badge_size),
            Vec2::splat(badge_size),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(2), palette.bg_elevated);
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
        let p0 = Pos2::new(badge_rect.left() + 2.0, badge_rect.bottom() - 2.0);
        let p1 = Pos2::new(badge_rect.right() - 2.0, badge_rect.top() + 2.0);
        painter.line_segment([p0, p1], Stroke::new(1.3_f32, palette.accent));
        painter.line_segment(
            [p1, Pos2::new(p1.x - badge_size * 0.45, p1.y)],
            Stroke::new(1.3_f32, palette.accent),
        );
        painter.line_segment(
            [p1, Pos2::new(p1.x, p1.y + badge_size * 0.45)],
            Stroke::new(1.3_f32, palette.accent),
        );
    }
}

/// Paints a crisp folder vector icon with custom accent color.
pub fn paint_folder_icon(painter: &Painter, rect: Rect, color: Color32, border: Color32) {
    let darker = Color32::from_rgb(
        (color.r() as f32 * 0.82) as u8,
        (color.g() as f32 * 0.82) as u8,
        (color.b() as f32 * 0.82) as u8,
    );
    paint_folder_shape(painter, rect, darker, color, border);
}

fn paint_folder_shape(
    painter: &Painter,
    rect: Rect,
    back_color: Color32,
    front_color: Color32,
    border: Color32,
) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));

    // Back tab
    let tab = Rect::from_min_max(
        Pos2::new(r.left() + s * 0.06, r.top() + s * 0.14),
        Pos2::new(r.left() + s * 0.48, r.top() + s * 0.42),
    );
    painter.rect_filled(tab, CornerRadius::same((s * 0.12).max(2.0) as u8), back_color);

    // Back plate
    let back_plate = Rect::from_min_max(
        Pos2::new(r.left() + s * 0.06, r.top() + s * 0.24),
        Pos2::new(r.right() - s * 0.06, r.bottom() - s * 0.12),
    );
    painter.rect_filled(
        back_plate,
        CornerRadius::same((s * 0.12).max(2.0) as u8),
        back_color,
    );

    // Front flap
    let front = Rect::from_min_max(
        Pos2::new(r.left() + s * 0.06, r.top() + s * 0.34),
        Pos2::new(r.right() - s * 0.06, r.bottom() - s * 0.12),
    );
    let radius = (s * 0.12).max(2.0) as u8;
    painter.rect_filled(front, CornerRadius::same(radius), front_color);
    painter.rect_stroke(
        front,
        CornerRadius::same(radius),
        Stroke::new(0.8_f32, with_alpha(border, 160)),
        egui::StrokeKind::Inside,
    );
    // Subtle top highlight line on front flap
    painter.line_segment(
        [
            Pos2::new(front.left() + s * 0.08, front.top() + 1.0),
            Pos2::new(front.right() - s * 0.08, front.top() + 1.0),
        ],
        Stroke::new(1.0_f32, Color32::from_white_alpha(60)),
    );
}

fn paint_file_shape(
    painter: &Painter,
    rect: Rect,
    cat: FileCategory,
    accent: Color32,
    palette: &ThemePalette,
) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::new(s * 0.78, s * 0.90));
    let fold = s * 0.22;

    let page_fill = palette.bg_elevated;
    let border = with_alpha(accent, 210);
    let corner = (s * 0.10).max(1.5) as u8;

    painter.rect_filled(r, CornerRadius::same(corner), page_fill);
    painter.rect_stroke(
        r,
        CornerRadius::same(corner),
        Stroke::new(1.1_f32, border),
        egui::StrokeKind::Inside,
    );

    // Folded dog-ear corner on top-right
    let dog_ear = Rect::from_min_max(
        Pos2::new(r.right() - fold, r.top()),
        Pos2::new(r.right(), r.top() + fold),
    );
    painter.rect_filled(dog_ear, CornerRadius::ZERO, palette.bg_primary);
    painter.line_segment(
        [
            Pos2::new(r.right() - fold, r.top()),
            Pos2::new(r.right() - fold, r.top() + fold),
        ],
        Stroke::new(1.0_f32, border),
    );
    painter.line_segment(
        [
            Pos2::new(r.right() - fold, r.top() + fold),
            Pos2::new(r.right(), r.top() + fold),
        ],
        Stroke::new(1.0_f32, border),
    );
    painter.line_segment(
        [
            Pos2::new(r.right() - fold, r.top()),
            Pos2::new(r.right(), r.top() + fold),
        ],
        Stroke::new(1.0_f32, border),
    );

    // Category-specific inner motif
    let cx = r.center().x;
    let cy = r.center().y + s * 0.08;
    let stroke = Stroke::new((s * 0.08).max(1.2), accent);

    match cat {
        FileCategory::Code => {
            // < / > brackets
            let dx = r.width() * 0.24;
            let dy = r.height() * 0.14;
            painter.line_segment(
                [Pos2::new(cx - dx * 0.4, cy - dy), Pos2::new(cx - dx, cy)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(cx - dx, cy), Pos2::new(cx - dx * 0.4, cy + dy)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(cx + dx * 0.4, cy - dy), Pos2::new(cx + dx, cy)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(cx + dx, cy), Pos2::new(cx + dx * 0.4, cy + dy)],
                stroke,
            );
        }
        FileCategory::Image => {
            // Mountain + sun
            let base_y = r.bottom() - r.height() * 0.20;
            let p1 = Pos2::new(r.left() + r.width() * 0.18, base_y);
            let p2 = Pos2::new(cx - r.width() * 0.06, cy - r.height() * 0.08);
            let p3 = Pos2::new(cx + r.width() * 0.10, base_y);
            let p4 = Pos2::new(r.right() - r.width() * 0.18, base_y);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
            painter.line_segment([p3, p4], stroke);
            painter.circle_filled(
                Pos2::new(r.right() - r.width() * 0.28, cy - r.height() * 0.14),
                (s * 0.07).max(1.3),
                accent,
            );
        }
        FileCategory::Archive => {
            // Zipper teeth
            for step in 0..3 {
                let y = r.top() + r.height() * (0.34 + step as f32 * 0.16);
                let x_off = if step % 2 == 0 { -1.5 } else { 1.5 };
                painter.line_segment(
                    [Pos2::new(cx + x_off - 2.0, y), Pos2::new(cx + x_off + 2.0, y)],
                    stroke,
                );
            }
        }
        FileCategory::Audio => {
            // Musical note
            let head = Pos2::new(cx - r.width() * 0.08, cy + r.height() * 0.14);
            painter.circle_filled(head, (s * 0.09).max(1.5), accent);
            let stem_top = Pos2::new(head.x + (s * 0.07).max(1.2), cy - r.height() * 0.16);
            painter.line_segment(
                [Pos2::new(stem_top.x, head.y), stem_top],
                stroke,
            );
            painter.line_segment(
                [stem_top, Pos2::new(stem_top.x + r.width() * 0.18, stem_top.y + 2.0)],
                stroke,
            );
        }
        FileCategory::Video => {
            // Play triangle
            let tri_r = r.width() * 0.20;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(cx - tri_r * 0.6, cy - tri_r),
                    Pos2::new(cx + tri_r, cy),
                    Pos2::new(cx - tri_r * 0.6, cy + tri_r),
                ],
                accent,
                Stroke::NONE,
            ));
        }
        FileCategory::Exe => {
            // >_ prompt
            let lx = r.left() + r.width() * 0.22;
            painter.line_segment(
                [Pos2::new(lx, cy - 2.5), Pos2::new(lx + 3.0, cy)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(lx + 3.0, cy), Pos2::new(lx, cy + 2.5)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(lx + 5.0, cy + 2.5), Pos2::new(lx + 9.0, cy + 2.5)],
                stroke,
            );
        }
        FileCategory::Doc | FileCategory::Binary | FileCategory::Folder => {
            // Clean horizontal document lines
            let lx = r.left() + r.width() * 0.22;
            let rx = r.right() - r.width() * 0.22;
            painter.line_segment(
                [Pos2::new(lx, cy - r.height() * 0.10), Pos2::new(rx, cy - r.height() * 0.10)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(lx, cy + r.height() * 0.04), Pos2::new(rx - 2.0, cy + r.height() * 0.04)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(lx, cy + r.height() * 0.18), Pos2::new(cx + 1.0, cy + r.height() * 0.18)],
                stroke,
            );
        }
    }
}

/// Paints a Windows drive icon inside `rect`.
pub fn paint_drive_icon(
    painter: &Painter,
    rect: Rect,
    kind: DriveKind,
    palette: &ThemePalette,
) {
    let s = rect.width().min(rect.height());
    let color = match kind {
        DriveKind::Fixed => palette.accent,
        DriveKind::Removable => palette.success,
        DriveKind::Network => palette.info,
        DriveKind::CdRom => palette.warning,
        DriveKind::RamDisk => Color32::from_rgb(0xBC, 0x8C, 0xFF),
        DriveKind::Unknown => palette.text_muted,
    };
    let box_rect = Rect::from_center_size(rect.center(), Vec2::new(s * 0.86, s * 0.58));
    painter.rect_filled(box_rect, CornerRadius::same(3), palette.bg_elevated);
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(3),
        Stroke::new(1.2_f32, color),
        egui::StrokeKind::Inside,
    );
    // Activity LED dot
    painter.circle_filled(
        Pos2::new(box_rect.right() - s * 0.16, box_rect.center().y),
        (s * 0.08).max(1.4),
        color,
    );
    if kind == DriveKind::Network {
        let mid_x = box_rect.center().x;
        let btm = box_rect.bottom();
        painter.line_segment(
            [Pos2::new(mid_x, btm), Pos2::new(mid_x, rect.bottom() - 1.0)],
            Stroke::new(1.2_f32, color),
        );
        painter.line_segment(
            [
                Pos2::new(box_rect.left() + 2.0, rect.bottom() - 1.0),
                Pos2::new(box_rect.right() - 2.0, rect.bottom() - 1.0),
            ],
            Stroke::new(1.2_f32, color),
        );
    }
}

/// Paints a small colored tag dot.
pub fn paint_tag_dot(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    tag: TagColor,
    border: Color32,
) {
    let fill = ThemePalette::tag_color(tag);
    painter.circle_filled(center, radius, fill);
    painter.circle_stroke(center, radius, Stroke::new(0.8_f32, with_alpha(border, 160)));
}

/// Paints a compact pill for a Git status badge (`M`, `A`, `?`, `D`, `!`).
pub fn paint_git_pill(
    painter: &Painter,
    rect: Rect,
    status: GitFileStatus,
    palette: &ThemePalette,
) {
    let (label, color) = git_badge(status, palette);
    if label.is_empty() {
        return;
    }
    painter.rect_filled(rect, CornerRadius::same(3), with_alpha(color, 36));
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(0.8_f32, with_alpha(color, 180)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace((rect.height() * 0.68).clamp(9.5, 12.0)),
        color,
    );
}

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}
