use crate::model::{DriveKind, FileEntry, GitFileStatus, TagColor};
use crate::ui::theme::{contrast_fg, ThemePalette};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, Vec2,
};

/// Semantic file category used for vector icon rendering and badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileCategory {
    Folder,
    Code,
    Config,
    Markdown,
    Pdf,
    Spreadsheet,
    Presentation,
    Database,
    Image,
    Archive,
    Audio,
    Video,
    Doc,
    Exe,
    Font,
    DiskImage,
    System,
    Shortcut,
    Binary,
}

/// Navigation & chrome glyph variants rendered with `Painter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavIconKind {
    Back,
    Forward,
    Up,
    Refresh,
    Edit,
    Close,
    Plus,
    ChevronRight,
    ChevronDown,
}

/// File pane view mode glyph variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewIconKind {
    Details,
    Grid,
    Compact,
}

/// Known user folder glyph variants for sidebar Quick Access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownFolderKind {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
    Home,
}

impl KnownFolderKind {
    pub fn from_key(key: &str) -> Self {
        match key {
            "folder.desktop" => Self::Desktop,
            "folder.downloads" => Self::Downloads,
            "folder.documents" => Self::Documents,
            "folder.pictures" => Self::Pictures,
            "folder.music" => Self::Music,
            "folder.videos" => Self::Videos,
            _ => Self::Home,
        }
    }
}

fn classify_ext_lower(ext: &str) -> FileCategory {
    match ext {
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "cc" | "h" | "hpp" | "go"
        | "java" | "cs" | "rb" | "php" | "html" | "css" | "scss" | "sh" | "lua" | "zig"
        | "kt" | "swift" | "vue" | "svelte" => FileCategory::Code,
        "toml" | "json" | "jsonc" | "yaml" | "yml" | "xml" | "ini" | "cfg" | "conf" | "env"
        | "lock" => FileCategory::Config,
        "md" | "mdx" => FileCategory::Markdown,
        "pdf" => FileCategory::Pdf,
        "xlsx" | "xls" | "csv" | "tsv" | "ods" => FileCategory::Spreadsheet,
        "pptx" | "ppt" | "odp" | "key" => FileCategory::Presentation,
        "sql" | "db" | "sqlite" | "sqlite3" | "mdb" => FileCategory::Database,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "tiff" | "tif"
        | "avif" | "heic" => FileCategory::Image,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" => FileCategory::Archive,
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" | "opus" | "wma" => FileCategory::Audio,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" => FileCategory::Video,
        "txt" | "doc" | "docx" | "rtf" | "odt" | "log" => FileCategory::Doc,
        "exe" | "msi" | "bat" | "ps1" | "cmd" | "com" | "appx" | "msix" => FileCategory::Exe,
        "ttf" | "otf" | "woff" | "woff2" | "eot" => FileCategory::Font,
        "iso" | "img" | "vhd" | "vhdx" | "dmg" => FileCategory::DiskImage,
        "dll" | "sys" | "drv" | "so" | "dylib" => FileCategory::System,
        "lnk" | "url" => FileCategory::Shortcut,
        _ => FileCategory::Binary,
    }
}

pub fn classify_entry(entry: &FileEntry) -> FileCategory {
    if entry.is_dir() {
        return FileCategory::Folder;
    }
    let ext = entry.extension.to_ascii_lowercase();
    classify_ext_lower(&ext)
}

fn badge_for_ext_lower(ext: &str, cat: FileCategory, palette: &ThemePalette) -> (&'static str, Color32) {
    let accent = match ext {
        "lock" => Color32::from_rgb(0xA3, 0x90, 0x6A),
        "toml" | "ini" | "cfg" | "conf" | "env" => Color32::from_rgb(0xE0, 0x8A, 0x4E),
        "yaml" | "yml" => Color32::from_rgb(0xE0, 0x6C, 0x75),
        "md" | "mdx" => Color32::from_rgb(0x56, 0xB6, 0xC2),
        "json" | "jsonc" => Color32::from_rgb(0xE5, 0xC0, 0x7B),
        "rs" => Color32::from_rgb(0xDE, 0x6E, 0x4B),
        "py" => Color32::from_rgb(0x52, 0xA8, 0xE6),
        "ts" | "tsx" => Color32::from_rgb(0x4E, 0x9A, 0xF1),
        "js" | "jsx" => Color32::from_rgb(0xEB, 0xCB, 0x67),
        "pdf" => palette.error,
        _ => match cat {
            FileCategory::Folder => palette.accent,
            FileCategory::Code => palette.info,
            FileCategory::Config => Color32::from_rgb(0xE0, 0x8A, 0x4E),
            FileCategory::Markdown => Color32::from_rgb(0x56, 0xB6, 0xC2),
            FileCategory::Pdf => palette.error,
            FileCategory::Spreadsheet => palette.success,
            FileCategory::Presentation => Color32::from_rgb(0xE8, 0x79, 0x43),
            FileCategory::Database => Color32::from_rgb(0xA8, 0x8B, 0xFA),
            FileCategory::Image => palette.success,
            FileCategory::Archive => palette.warning,
            FileCategory::Audio => Color32::from_rgb(0xBC, 0x8C, 0xFF),
            FileCategory::Video => Color32::from_rgb(0xFB, 0x8F, 0x44),
            FileCategory::Doc => palette.text_secondary,
            FileCategory::Exe => palette.error,
            FileCategory::Font => Color32::from_rgb(0xE8, 0x6C, 0xA5),
            FileCategory::DiskImage => Color32::from_rgb(0x7C, 0xB7, 0xFF),
            FileCategory::System => palette.text_secondary,
            FileCategory::Shortcut => palette.info,
            FileCategory::Binary => palette.text_muted,
        },
    };
    let tag = match cat {
        FileCategory::Folder => "[DIR]",
        FileCategory::Code => "[CODE]",
        FileCategory::Config => "[CFG]",
        FileCategory::Markdown => "[MD]",
        FileCategory::Pdf => "[PDF]",
        FileCategory::Spreadsheet => "[TBL]",
        FileCategory::Presentation => "[SLD]",
        FileCategory::Database => "[DB]",
        FileCategory::Image => "[IMG]",
        FileCategory::Archive => "[ZIP]",
        FileCategory::Audio => "[AUD]",
        FileCategory::Video => "[VID]",
        FileCategory::Doc => "[DOC]",
        FileCategory::Exe => "[EXE]",
        FileCategory::Font => "[FNT]",
        FileCategory::DiskImage => "[ISO]",
        FileCategory::System => "[SYS]",
        FileCategory::Shortcut => "[LNK]",
        FileCategory::Binary => "[BIN]",
    };
    (tag, accent)
}

/// Returns a crisp icon badge label and semantic accent color for a `FileEntry`.
pub fn entry_badge(entry: &FileEntry, palette: &ThemePalette) -> (&'static str, Color32) {
    if entry.is_dir() {
        return ("[DIR]", palette.accent);
    }
    let ext = entry.extension.to_ascii_lowercase();
    let cat = classify_ext_lower(&ext);
    badge_for_ext_lower(&ext, cat, palette)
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
    paint_entry_icon_ex(painter, rect, entry, palette, false, true);
}

/// Paints a crisp vector icon for a `FileEntry` with optional cut-state dimming + scissors badge
/// and configurable folder icon tinting (`show_folder_icons_color`).
pub fn paint_entry_icon_ex(
    painter: &Painter,
    rect: Rect,
    entry: &FileEntry,
    palette: &ThemePalette,
    is_cut: bool,
    show_folder_icons_color: bool,
) {
    let alpha: u8 = match (is_cut, entry.is_hidden()) {
        (true, true) => 105,
        (true, false) => 128,
        (false, true) => 155,
        (false, false) => 255,
    };

    if entry.is_dir() {
        let (base, front) = if show_folder_icons_color {
            if entry.name.eq_ignore_ascii_case(".git") {
                (
                    Color32::from_rgb(0xC9, 0x52, 0x39),
                    Color32::from_rgb(0xE0, 0x6C, 0x53),
                )
            } else if entry.name.eq_ignore_ascii_case("src") {
                (
                    Color32::from_rgb(0x3B, 0x82, 0xC4),
                    Color32::from_rgb(0x5B, 0x9E, 0xE2),
                )
            } else if entry.name.eq_ignore_ascii_case("docs") {
                (
                    Color32::from_rgb(0x36, 0x99, 0x8A),
                    Color32::from_rgb(0x4E, 0xB8, 0xA8),
                )
            } else if entry.name.eq_ignore_ascii_case("tests") {
                (
                    Color32::from_rgb(0x42, 0x9B, 0x57),
                    Color32::from_rgb(0x5E, 0xBA, 0x73),
                )
            } else if entry.name.eq_ignore_ascii_case("assets") {
                (
                    Color32::from_rgb(0x91, 0x61, 0xC7),
                    Color32::from_rgb(0xAE, 0x7E, 0xE2),
                )
            } else if entry.name.eq_ignore_ascii_case("target")
                || entry.name.eq_ignore_ascii_case("node_modules")
            {
                (
                    Color32::from_rgb(0xB8, 0x86, 0x38),
                    Color32::from_rgb(0xD2, 0x9C, 0x48),
                )
            } else {
                (
                    Color32::from_rgb(0xE8, 0xB3, 0x49),
                    Color32::from_rgb(0xF5, 0xC8, 0x62),
                )
            }
        } else {
            (palette.text_muted, palette.text_secondary)
        };
        paint_folder_shape(
            painter,
            rect,
            with_alpha(base, alpha),
            with_alpha(front, alpha),
            with_alpha(palette.border_strong, alpha),
        );
    } else {
        let ext_lower = entry.extension.to_ascii_lowercase();
        let cat = classify_ext_lower(&ext_lower);
        let (_, color) = badge_for_ext_lower(&ext_lower, cat, palette);
        paint_file_shape(
            painter,
            rect,
            cat,
            &ext_lower,
            with_alpha(color, alpha),
            alpha,
            palette,
        );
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

    if is_cut {
        paint_cut_badge(painter, rect, palette);
    }
}

/// Paints a small crisp scissors indicator badge on the bottom-right corner of an item icon/thumbnail.
pub fn paint_cut_badge(painter: &Painter, rect: Rect, palette: &ThemePalette) {
    let badge_size = (rect.width().min(rect.height()) * 0.46).clamp(9.0, 16.0);
    let badge_rect = Rect::from_min_size(
        Pos2::new(rect.right() - badge_size, rect.bottom() - badge_size),
        Vec2::splat(badge_size),
    );
    painter.rect_filled(badge_rect, CornerRadius::same(3), palette.bg_elevated);
    painter.rect_stroke(
        badge_rect,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, palette.warning),
        egui::StrokeKind::Inside,
    );
    let inner = badge_rect.shrink(1.8);
    paint_cut_icon(painter, inner, palette.warning);
}

/// Paints a crisp folder vector icon with custom accent color.
pub fn paint_folder_icon(painter: &Painter, rect: Rect, color: Color32, border: Color32) {
    let darker = Color32::from_rgba_unmultiplied(
        (color.r() as f32 * 0.82) as u8,
        (color.g() as f32 * 0.82) as u8,
        (color.b() as f32 * 0.82) as u8,
        color.a(),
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

    let tab = Rect::from_min_max(
        Pos2::new(r.left() + s * 0.06, r.top() + s * 0.14),
        Pos2::new(r.left() + s * 0.48, r.top() + s * 0.42),
    );
    painter.rect_filled(tab, CornerRadius::same((s * 0.12).max(2.0) as u8), back_color);

    let back_plate = Rect::from_min_max(
        Pos2::new(r.left() + s * 0.06, r.top() + s * 0.24),
        Pos2::new(r.right() - s * 0.06, r.bottom() - s * 0.12),
    );
    painter.rect_filled(
        back_plate,
        CornerRadius::same((s * 0.12).max(2.0) as u8),
        back_color,
    );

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
    ext_lower: &str,
    accent: Color32,
    alpha: u8,
    palette: &ThemePalette,
) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::new(s * 0.78, s * 0.90));
    let fold = (s * 0.22).max(3.0);

    let page_fill = with_alpha(palette.bg_elevated, alpha);
    let border = with_alpha(accent, ((alpha as f32 / 255.0) * 215.0) as u8);

    // 5-vertex clipped page body (eliminates any bg_primary cutout artifact on striped/selected rows)
    let pts = vec![
        Pos2::new(r.left(), r.top()),
        Pos2::new(r.right() - fold, r.top()),
        Pos2::new(r.right(), r.top() + fold),
        Pos2::new(r.right(), r.bottom()),
        Pos2::new(r.left(), r.bottom()),
    ];
    painter.add(Shape::convex_polygon(
        pts.clone(),
        page_fill,
        Stroke::NONE,
    ));
    painter.add(Shape::closed_line(pts, Stroke::new(1.1_f32, border)));

    // Translucent tinted dog-ear flap triangle inside the clipped corner
    let fold_pts = vec![
        Pos2::new(r.right() - fold, r.top()),
        Pos2::new(r.right() - fold, r.top() + fold),
        Pos2::new(r.right(), r.top() + fold),
    ];
    let fold_alpha = ((alpha as f32 / 255.0) * 60.0) as u8;
    painter.add(Shape::convex_polygon(
        fold_pts,
        with_alpha(accent, fold_alpha),
        Stroke::NONE,
    ));
    painter.line_segment(
        [
            Pos2::new(r.right() - fold, r.top()),
            Pos2::new(r.right() - fold, r.top() + fold),
        ],
        Stroke::new(0.95_f32, border),
    );
    painter.line_segment(
        [
            Pos2::new(r.right() - fold, r.top() + fold),
            Pos2::new(r.right(), r.top() + fold),
        ],
        Stroke::new(0.95_f32, border),
    );

    let show_ext_pill = s >= 28.0 && !ext_lower.is_empty() && ext_lower.len() <= 5;
    let cx = r.center().x;
    let cy = r.center().y + if show_ext_pill { -s * 0.04 } else { s * 0.08 };
    let stroke = Stroke::new((s * 0.08).clamp(1.1, 2.2), accent);

    match cat {
        FileCategory::Code => {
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
        FileCategory::Config => {
            let bx = r.width() * 0.18;
            let by = r.height() * 0.15;
            // Curly braces `{ }`
            painter.line_segment([Pos2::new(cx - bx * 0.45, cy - by), Pos2::new(cx - bx, cy - by * 0.4)], stroke);
            painter.line_segment([Pos2::new(cx - bx, cy - by * 0.4), Pos2::new(cx - bx, cy + by * 0.4)], stroke);
            painter.line_segment([Pos2::new(cx - bx, cy + by * 0.4), Pos2::new(cx - bx * 0.45, cy + by)], stroke);
            painter.line_segment([Pos2::new(cx + bx * 0.45, cy - by), Pos2::new(cx + bx, cy - by * 0.4)], stroke);
            painter.line_segment([Pos2::new(cx + bx, cy - by * 0.4), Pos2::new(cx + bx, cy + by * 0.4)], stroke);
            painter.line_segment([Pos2::new(cx + bx, cy + by * 0.4), Pos2::new(cx + bx * 0.45, cy + by)], stroke);
        }
        FileCategory::Markdown => {
            let mw = r.width() * 0.25;
            let mh = r.height() * 0.14;
            painter.line_segment([Pos2::new(cx - mw, cy + mh), Pos2::new(cx - mw, cy - mh)], stroke);
            painter.line_segment([Pos2::new(cx - mw, cy - mh), Pos2::new(cx, cy + mh * 0.2)], stroke);
            painter.line_segment([Pos2::new(cx, cy + mh * 0.2), Pos2::new(cx + mw, cy - mh)], stroke);
            painter.line_segment([Pos2::new(cx + mw, cy - mh), Pos2::new(cx + mw, cy + mh)], stroke);
        }
        FileCategory::Pdf => {
            let pw = r.width() * 0.24;
            let ph = r.height() * 0.12;
            let ribbon = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(pw * 2.0, ph * 1.9));
            painter.rect_filled(ribbon, CornerRadius::same(2), with_alpha(accent, ((alpha as f32 / 255.0) * 210.0) as u8));
            if s >= 16.0 {
                painter.text(
                    ribbon.center(),
                    Align2::CENTER_CENTER,
                    "PDF",
                    FontId::proportional((s * 0.24).clamp(6.5, 11.0)),
                    contrast_fg(accent),
                );
            }
        }
        FileCategory::Spreadsheet => {
            let box_r = Rect::from_center_size(
                Pos2::new(cx, cy),
                Vec2::new(r.width() * 0.56, r.height() * 0.36),
            );
            painter.rect_stroke(box_r, CornerRadius::same(1), stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(box_r.left(), box_r.center().y), Pos2::new(box_r.right(), box_r.center().y)], stroke);
            painter.line_segment([Pos2::new(box_r.center().x, box_r.top()), Pos2::new(box_r.center().x, box_r.bottom())], stroke);
        }
        FileCategory::Presentation => {
            let slide = Rect::from_center_size(
                Pos2::new(cx, cy),
                Vec2::new(r.width() * 0.56, r.height() * 0.34),
            );
            painter.rect_filled(slide, CornerRadius::same(1), with_alpha(accent, ((alpha as f32 / 255.0) * 65.0) as u8));
            painter.rect_stroke(slide, CornerRadius::same(1), stroke, egui::StrokeKind::Inside);
        }
        FileCategory::Database => {
            let dw = r.width() * 0.26;
            let dh = r.height() * 0.16;
            for step in [-1.0_f32, 0.0, 1.0] {
                let y = cy + step * dh * 0.9;
                painter.line_segment([Pos2::new(cx - dw, y), Pos2::new(cx + dw, y)], stroke);
            }
            painter.line_segment([Pos2::new(cx - dw, cy - dh * 0.9), Pos2::new(cx - dw, cy + dh * 0.9)], stroke);
            painter.line_segment([Pos2::new(cx + dw, cy - dh * 0.9), Pos2::new(cx + dw, cy + dh * 0.9)], stroke);
        }
        FileCategory::Image => {
            let base_y = cy + r.height() * 0.16;
            let p1 = Pos2::new(r.left() + r.width() * 0.18, base_y);
            let p2 = Pos2::new(cx - r.width() * 0.06, cy - r.height() * 0.12);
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
            let half_tooth = r.width() * 0.12;
            let x_shift = r.width() * 0.08;
            for step in 0..3 {
                let y = cy - r.height() * 0.14 + step as f32 * r.height() * 0.14;
                let x_off = if step % 2 == 0 { -x_shift } else { x_shift };
                painter.line_segment(
                    [
                        Pos2::new(cx + x_off - half_tooth, y),
                        Pos2::new(cx + x_off + half_tooth, y),
                    ],
                    stroke,
                );
            }
        }
        FileCategory::Audio => {
            let head = Pos2::new(cx - r.width() * 0.08, cy + r.height() * 0.12);
            painter.circle_filled(head, (s * 0.09).max(1.5), accent);
            let stem_top = Pos2::new(head.x + (s * 0.07).max(1.2), cy - r.height() * 0.16);
            painter.line_segment([Pos2::new(stem_top.x, head.y), stem_top], stroke);
            painter.line_segment(
                [stem_top, Pos2::new(stem_top.x + r.width() * 0.18, stem_top.y + r.height() * 0.08)],
                stroke,
            );
        }
        FileCategory::Video => {
            let tri_r = r.width() * 0.20;
            painter.add(Shape::convex_polygon(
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
            let lx = r.left() + r.width() * 0.22;
            let dx = r.width() * 0.22;
            let dy = r.height() * 0.11;
            painter.line_segment([Pos2::new(lx, cy - dy), Pos2::new(lx + dx, cy)], stroke);
            painter.line_segment([Pos2::new(lx + dx, cy), Pos2::new(lx, cy + dy)], stroke);
            painter.line_segment(
                [
                    Pos2::new(cx + r.width() * 0.04, cy + dy),
                    Pos2::new(r.right() - r.width() * 0.20, cy + dy),
                ],
                stroke,
            );
        }
        FileCategory::Font => {
            painter.text(
                Pos2::new(cx, cy),
                Align2::CENTER_CENTER,
                "Aa",
                FontId::proportional((s * 0.34).clamp(8.0, 15.0)),
                accent,
            );
        }
        FileCategory::DiskImage => {
            let rad = (r.width() * 0.24).max(2.5);
            painter.circle_stroke(Pos2::new(cx, cy), rad, stroke);
            painter.circle_filled(Pos2::new(cx, cy), (rad * 0.28).max(1.0), accent);
        }
        FileCategory::System => {
            let rad = (r.width() * 0.18).max(2.0);
            painter.circle_stroke(Pos2::new(cx, cy), rad, stroke);
            for i in 0..4 {
                let a = i as f32 * std::f32::consts::FRAC_PI_2;
                painter.line_segment(
                    [
                        Pos2::new(cx + rad * a.cos(), cy + rad * a.sin()),
                        Pos2::new(cx + (rad * 1.45) * a.cos(), cy + (rad * 1.45) * a.sin()),
                    ],
                    stroke,
                );
            }
        }
        FileCategory::Shortcut => {
            let d = r.width() * 0.20;
            let p0 = Pos2::new(cx - d, cy + d);
            let p1 = Pos2::new(cx + d, cy - d);
            painter.line_segment([p0, p1], stroke);
            painter.line_segment([p1, Pos2::new(p1.x - d * 0.9, p1.y)], stroke);
            painter.line_segment([p1, Pos2::new(p1.x, p1.y + d * 0.9)], stroke);
        }
        FileCategory::Binary => {
            // 2×2 tiny byte matrix to distinguish Binary from lined Doc
            let step = r.width() * 0.14;
            let dot_r = (s * 0.055).max(1.0);
            for dx in [-step, step] {
                for dy in [-step, step] {
                    painter.circle_filled(Pos2::new(cx + dx, cy + dy), dot_r, accent);
                }
            }
        }
        FileCategory::Doc | FileCategory::Folder => {
            let lx = r.left() + r.width() * 0.22;
            let rx = r.right() - r.width() * 0.22;
            painter.line_segment(
                [
                    Pos2::new(lx, cy - r.height() * 0.10),
                    Pos2::new(rx, cy - r.height() * 0.10),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(lx, cy + r.height() * 0.04),
                    Pos2::new(rx - r.width() * 0.08, cy + r.height() * 0.04),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(lx, cy + r.height() * 0.18),
                    Pos2::new(cx + r.width() * 0.06, cy + r.height() * 0.18),
                ],
                stroke,
            );
        }
    }

    if show_ext_pill && cat != FileCategory::Pdf {
        let label = ext_lower.to_ascii_uppercase();
        let pill_h = (s * 0.26).clamp(10.0, 14.0);
        let pill_r = Rect::from_min_max(
            Pos2::new(r.left() + r.width() * 0.10, r.bottom() - pill_h - r.height() * 0.08),
            Pos2::new(r.right() - r.width() * 0.10, r.bottom() - r.height() * 0.08),
        );
        let pill_fill = with_alpha(accent, ((alpha as f32 / 255.0) * 215.0) as u8);
        painter.rect_filled(pill_r, CornerRadius::same(3), pill_fill);
        painter.text(
            pill_r.center(),
            Align2::CENTER_CENTER,
            &label,
            FontId::proportional((pill_h * 0.70).clamp(7.0, 9.5)),
            with_alpha(contrast_fg(accent), alpha),
        );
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

/// Paints navigation & chrome glyphs (`Back`, `Forward`, `Up`, `Refresh`, `Edit`, `Close`, `Plus`, chevrons).
pub fn paint_nav_icon(painter: &Painter, rect: Rect, kind: NavIconKind, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let sw = (s * 0.12).clamp(1.2, 2.0);
    let st = Stroke::new(sw, color);
    let r = s * 0.28;

    match kind {
        NavIconKind::Back => {
            let left = Pos2::new(c.x - r, c.y);
            let right = Pos2::new(c.x + r, c.y);
            painter.line_segment([left, right], st);
            painter.line_segment([left, Pos2::new(c.x - r * 0.1, c.y - r * 0.85)], st);
            painter.line_segment([left, Pos2::new(c.x - r * 0.1, c.y + r * 0.85)], st);
        }
        NavIconKind::Forward => {
            let left = Pos2::new(c.x - r, c.y);
            let right = Pos2::new(c.x + r, c.y);
            painter.line_segment([left, right], st);
            painter.line_segment([right, Pos2::new(c.x + r * 0.1, c.y - r * 0.85)], st);
            painter.line_segment([right, Pos2::new(c.x + r * 0.1, c.y + r * 0.85)], st);
        }
        NavIconKind::Up => {
            let top = Pos2::new(c.x, c.y - r);
            let bot = Pos2::new(c.x, c.y + r);
            painter.line_segment([top, bot], st);
            painter.line_segment([top, Pos2::new(c.x - r * 0.85, c.y - r * 0.1)], st);
            painter.line_segment([top, Pos2::new(c.x + r * 0.85, c.y - r * 0.1)], st);
        }
        NavIconKind::Refresh => {
            let arc_r = s * 0.30;
            let steps = 12;
            let start = -0.3_f32;
            let end = std::f32::consts::TAU * 0.78;
            let mut pts = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let a = start + (end - start) * (i as f32 / steps as f32);
                pts.push(Pos2::new(c.x + arc_r * a.cos(), c.y + arc_r * a.sin()));
            }
            painter.add(Shape::line(pts, st));
            let tip = Pos2::new(c.x + arc_r * start.cos(), c.y + arc_r * start.sin());
            painter.line_segment(
                [tip, Pos2::new(tip.x - s * 0.20, tip.y - s * 0.04)],
                st,
            );
            painter.line_segment(
                [tip, Pos2::new(tip.x + s * 0.04, tip.y - s * 0.20)],
                st,
            );
        }
        NavIconKind::Edit => {
            let p0 = Pos2::new(c.x - r * 0.9, c.y + r * 0.9);
            let p1 = Pos2::new(c.x + r * 0.6, c.y - r * 0.6);
            let tip = Pos2::new(c.x + r * 0.9, c.y - r * 0.9);
            painter.line_segment([p0, p1], Stroke::new((sw * 1.3).max(1.6), color));
            painter.line_segment([p1, tip], st);
            painter.line_segment(
                [p0, Pos2::new(p0.x, p0.y - r * 0.35)],
                Stroke::new(1.0_f32, color),
            );
            painter.line_segment(
                [p0, Pos2::new(p0.x + r * 0.35, p0.y)],
                Stroke::new(1.0_f32, color),
            );
        }
        NavIconKind::Close => {
            let cr = s * 0.24;
            painter.line_segment(
                [Pos2::new(c.x - cr, c.y - cr), Pos2::new(c.x + cr, c.y + cr)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + cr, c.y - cr), Pos2::new(c.x - cr, c.y + cr)],
                st,
            );
        }
        NavIconKind::Plus => {
            let pr = s * 0.28;
            painter.line_segment([Pos2::new(c.x - pr, c.y), Pos2::new(c.x + pr, c.y)], st);
            painter.line_segment([Pos2::new(c.x, c.y - pr), Pos2::new(c.x, c.y + pr)], st);
        }
        NavIconKind::ChevronRight => {
            let cw = s * 0.16;
            let ch = s * 0.26;
            painter.line_segment(
                [Pos2::new(c.x - cw * 0.5, c.y - ch), Pos2::new(c.x + cw, c.y)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + cw, c.y), Pos2::new(c.x - cw * 0.5, c.y + ch)],
                st,
            );
        }
        NavIconKind::ChevronDown => {
            let cw = s * 0.26;
            let ch = s * 0.16;
            painter.line_segment(
                [Pos2::new(c.x - cw, c.y - ch * 0.5), Pos2::new(c.x, c.y + ch)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y + ch), Pos2::new(c.x + cw, c.y - ch * 0.5)],
                st,
            );
        }
    }
}

/// Paints Details / Grid / Compact view mode glyphs.
pub fn paint_view_icon(painter: &Painter, rect: Rect, kind: ViewIconKind, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.72));
    let st = Stroke::new((s * 0.10).clamp(1.2, 1.8), color);

    match kind {
        ViewIconKind::Details => {
            for i in 0..3 {
                let y = b.top() + b.height() * (0.20 + i as f32 * 0.30);
                painter.circle_filled(Pos2::new(b.left() + 1.2, y), (s * 0.06).max(1.1), color);
                painter.line_segment(
                    [Pos2::new(b.left() + s * 0.18, y), Pos2::new(b.right(), y)],
                    st,
                );
            }
        }
        ViewIconKind::Grid => {
            let cell = b.width() * 0.40;
            let gap = b.width() - cell * 2.0;
            for row in 0..2 {
                for col in 0..2 {
                    let cell_rect = Rect::from_min_size(
                        Pos2::new(
                            b.left() + col as f32 * (cell + gap),
                            b.top() + row as f32 * (cell + gap),
                        ),
                        Vec2::splat(cell),
                    );
                    painter.rect_stroke(
                        cell_rect,
                        CornerRadius::same(1),
                        st,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        ViewIconKind::Compact => {
            let col_w = b.width() * 0.42;
            for col in 0..2 {
                let x0 = b.left() + col as f32 * (b.width() - col_w);
                for row in 0..3 {
                    let y = b.top() + b.height() * (0.20 + row as f32 * 0.30);
                    painter.line_segment([Pos2::new(x0, y), Pos2::new(x0 + col_w, y)], st);
                }
            }
        }
    }
}

/// Paints a sliders/gear settings icon.
pub fn paint_settings_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let st = Stroke::new((s * 0.10).clamp(1.2, 1.7), color);
    let r_inner = s * 0.15;
    let r_outer = s * 0.29;
    painter.circle_stroke(c, r_inner, st);
    painter.circle_stroke(c, r_outer, Stroke::new(st.width * 0.9, with_alpha(color, 180)));
    for i in 0..6 {
        let a = i as f32 * (std::f32::consts::TAU / 6.0);
        let p0 = Pos2::new(c.x + r_outer * a.cos(), c.y + r_outer * a.sin());
        let p1 = Pos2::new(
            c.x + (r_outer + s * 0.10) * a.cos(),
            c.y + (r_outer + s * 0.10) * a.sin(),
        );
        painter.line_segment([p0, p1], st);
    }
}

/// Paints a split-circle theme/palette icon.
pub fn paint_palette_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let r = s * 0.34;
    painter.circle_stroke(c, r, Stroke::new((s * 0.10).clamp(1.2, 1.7), color));
    let mut half_pts = Vec::with_capacity(12);
    for i in 0..=10 {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 10.0);
        half_pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    painter.add(Shape::convex_polygon(half_pts, color, Stroke::NONE));
}

/// Paints a crisp command-palette bolt/prompt icon (replaces Mac `⌘` on Windows).
pub fn paint_command_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.74));
    let st = Stroke::new((s * 0.10).clamp(1.2, 1.8), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let cy = b.center().y;
    let lx = b.left() + b.width() * 0.24;
    let dx = b.width() * 0.22;
    let dy = b.height() * 0.20;
    painter.line_segment([Pos2::new(lx, cy - dy), Pos2::new(lx + dx, cy)], st);
    painter.line_segment([Pos2::new(lx + dx, cy), Pos2::new(lx, cy + dy)], st);
    painter.line_segment(
        [
            Pos2::new(b.center().x + b.width() * 0.04, cy + dy),
            Pos2::new(b.right() - b.width() * 0.20, cy + dy),
        ],
        st,
    );
}

/// Paints a Git branch fork icon (replaces `⎇`).
pub fn paint_branch_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.72));
    let st = Stroke::new((s * 0.11).clamp(1.2, 1.7), color);
    let r = (s * 0.11).max(1.5);
    let top_l = Pos2::new(b.left() + r, b.top() + r);
    let bot_l = Pos2::new(b.left() + r, b.bottom() - r);
    let top_r = Pos2::new(b.right() - r, b.top() + r);
    painter.line_segment([top_l, bot_l], st);
    painter.line_segment([Pos2::new(b.left() + r, b.center().y + 1.0), top_r], st);
    painter.circle_filled(top_l, r, color);
    painter.circle_filled(bot_l, r, color);
    painter.circle_filled(top_r, r, color);
}

/// Paints a Recycle Bin / Trash icon (replaces `🗑`).
pub fn paint_trash_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::new(s * 0.66, s * 0.76));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.6), color);
    let lid_y = b.top() + b.height() * 0.22;
    painter.line_segment([Pos2::new(b.left(), lid_y), Pos2::new(b.right(), lid_y)], st);
    painter.line_segment(
        [
            Pos2::new(b.center().x - b.width() * 0.22, b.top()),
            Pos2::new(b.center().x + b.width() * 0.22, b.top()),
        ],
        st,
    );
    let can = Rect::from_min_max(
        Pos2::new(b.left() + b.width() * 0.12, lid_y),
        Pos2::new(b.right() - b.width() * 0.12, b.bottom()),
    );
    painter.rect_stroke(can, CornerRadius::same(1), st, egui::StrokeKind::Inside);
    let inner_top = can.top() + can.height() * 0.22;
    let inner_bot = can.bottom() - can.height() * 0.18;
    painter.line_segment(
        [
            Pos2::new(can.center().x - can.width() * 0.18, inner_top),
            Pos2::new(can.center().x - can.width() * 0.18, inner_bot),
        ],
        Stroke::new(1.0_f32, color),
    );
    painter.line_segment(
        [
            Pos2::new(can.center().x + can.width() * 0.18, inner_top),
            Pos2::new(can.center().x + can.width() * 0.18, inner_bot),
        ],
        Stroke::new(1.0_f32, color),
    );
}

/// Paints a pin/shelf icon (replaces `📌`).
pub fn paint_pin_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    let head_r = s * 0.20;
    let head_c = Pos2::new(c.x + s * 0.12, c.y - s * 0.14);
    painter.circle_stroke(head_c, head_r, st);
    painter.line_segment(
        [
            Pos2::new(head_c.x - head_r * 0.65, head_c.y + head_r * 0.65),
            Pos2::new(c.x - s * 0.28, c.y + s * 0.28),
        ],
        st,
    );
}

/// Paints a terminal prompt icon `>_`.
pub fn paint_terminal_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::new(s * 0.78, s * 0.64));
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let cy = b.center().y;
    let lx = b.left() + b.width() * 0.22;
    let dx = b.width() * 0.20;
    let dy = b.height() * 0.20;
    painter.line_segment([Pos2::new(lx, cy - dy), Pos2::new(lx + dx, cy)], st);
    painter.line_segment([Pos2::new(lx + dx, cy), Pos2::new(lx, cy + dy)], st);
    painter.line_segment(
        [
            Pos2::new(b.center().x + b.width() * 0.04, cy + dy),
            Pos2::new(b.right() - b.width() * 0.20, cy + dy),
        ],
        st,
    );
}

/// Paints a dual-pane split icon.
pub fn paint_split_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::new(s * 0.78, s * 0.66));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.6), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    painter.line_segment(
        [Pos2::new(b.center().x, b.top()), Pos2::new(b.center().x, b.bottom())],
        st,
    );
}

/// Paints a right-docked preview pane icon.
pub fn paint_preview_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::new(s * 0.78, s * 0.66));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.6), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let div_x = b.left() + b.width() * 0.58;
    painter.line_segment([Pos2::new(div_x, b.top()), Pos2::new(div_x, b.bottom())], st);
    let preview_fill = Rect::from_min_max(
        Pos2::new(div_x + 1.5, b.top() + 1.5),
        Pos2::new(b.right() - 1.5, b.bottom() - 1.5),
    );
    painter.rect_filled(preview_fill, CornerRadius::ZERO, with_alpha(color, 70));
}

/// Paints a distinct icon for Quick Access known folders (`Desktop`, `Downloads`, `Documents`, etc.).
pub fn paint_known_folder_icon(
    painter: &Painter,
    rect: Rect,
    kind: KnownFolderKind,
    color: Color32,
    palette: &ThemePalette,
) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.80));
    let st = Stroke::new((s * 0.10).clamp(1.2, 1.7), color);

    match kind {
        KnownFolderKind::Desktop => {
            let monitor = Rect::from_min_max(
                b.min,
                Pos2::new(b.right(), b.bottom() - b.height() * 0.22),
            );
            painter.rect_stroke(monitor, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    Pos2::new(b.center().x, monitor.bottom()),
                    Pos2::new(b.center().x, b.bottom()),
                ],
                st,
            );
            painter.line_segment(
                [
                    Pos2::new(b.center().x - b.width() * 0.25, b.bottom()),
                    Pos2::new(b.center().x + b.width() * 0.25, b.bottom()),
                ],
                st,
            );
        }
        KnownFolderKind::Downloads => {
            let top = Pos2::new(b.center().x, b.top() + 1.0);
            let tip = Pos2::new(b.center().x, b.bottom() - b.height() * 0.26);
            painter.line_segment([top, tip], st);
            painter.line_segment(
                [tip, Pos2::new(tip.x - b.width() * 0.26, tip.y - b.height() * 0.24)],
                st,
            );
            painter.line_segment(
                [tip, Pos2::new(tip.x + b.width() * 0.26, tip.y - b.height() * 0.24)],
                st,
            );
            let tray_y = b.bottom() - 1.0;
            painter.line_segment(
                [Pos2::new(b.left() + 1.0, tray_y), Pos2::new(b.right() - 1.0, tray_y)],
                st,
            );
        }
        KnownFolderKind::Documents => {
            let page = Rect::from_center_size(b.center(), Vec2::new(b.width() * 0.78, b.height() * 0.94));
            painter.rect_stroke(page, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            for i in 0..3 {
                let y = page.top() + page.height() * (0.28 + i as f32 * 0.22);
                painter.line_segment(
                    [Pos2::new(page.left() + 2.5, y), Pos2::new(page.right() - 2.5, y)],
                    Stroke::new(1.0_f32, color),
                );
            }
        }
        KnownFolderKind::Pictures => {
            painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            let base_y = b.bottom() - 2.0;
            painter.line_segment(
                [
                    Pos2::new(b.left() + 2.0, base_y),
                    Pos2::new(b.center().x - 1.0, b.center().y),
                ],
                st,
            );
            painter.line_segment(
                [
                    Pos2::new(b.center().x - 1.0, b.center().y),
                    Pos2::new(b.right() - 2.0, base_y),
                ],
                st,
            );
            painter.circle_filled(
                Pos2::new(b.right() - b.width() * 0.28, b.top() + b.height() * 0.30),
                (s * 0.08).max(1.2),
                color,
            );
        }
        KnownFolderKind::Music => {
            let head1 = Pos2::new(b.left() + b.width() * 0.28, b.bottom() - b.height() * 0.20);
            let head2 = Pos2::new(b.right() - b.width() * 0.22, b.bottom() - b.height() * 0.28);
            let r = (s * 0.11).max(1.5);
            painter.circle_filled(head1, r, color);
            painter.circle_filled(head2, r, color);
            let top1 = Pos2::new(head1.x + r * 0.7, b.top() + b.height() * 0.18);
            let top2 = Pos2::new(head2.x + r * 0.7, b.top() + b.height() * 0.10);
            painter.line_segment([Pos2::new(top1.x, head1.y), top1], st);
            painter.line_segment([Pos2::new(top2.x, head2.y), top2], st);
            painter.line_segment([top1, top2], st);
        }
        KnownFolderKind::Videos => {
            painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            let tri_r = b.width() * 0.22;
            let c = b.center();
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - tri_r * 0.55, c.y - tri_r),
                    Pos2::new(c.x + tri_r, c.y),
                    Pos2::new(c.x - tri_r * 0.55, c.y + tri_r),
                ],
                color,
                Stroke::NONE,
            ));
        }
        KnownFolderKind::Home => {
            let c = b.center();
            let roof_top = Pos2::new(c.x, b.top());
            let roof_l = Pos2::new(b.left(), c.y - 1.0);
            let roof_r = Pos2::new(b.right(), c.y - 1.0);
            painter.line_segment([roof_l, roof_top], st);
            painter.line_segment([roof_top, roof_r], st);
            let body = Rect::from_min_max(
                Pos2::new(b.left() + b.width() * 0.18, c.y - 1.0),
                Pos2::new(b.right() - b.width() * 0.18, b.bottom()),
            );
            painter.rect_stroke(body, CornerRadius::ZERO, st, egui::StrokeKind::Inside);
            let _ = palette;
        }
    }
}

/// Paints a new-folder `+` glyph.
pub fn paint_folder_plus_icon(painter: &Painter, rect: Rect, color: Color32) {
    paint_folder_icon(painter, rect, color, with_alpha(color, 190));
    let s = rect.width().min(rect.height());
    let badge = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y + s * 0.08),
        Vec2::splat(s * 0.42),
    );
    paint_nav_icon(painter, badge, NavIconKind::Plus, contrast_fg(color));
}

/// Paints overlapping sheets for Copy.
pub fn paint_copy_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.76));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.5), color);
    let back = Rect::from_min_size(b.min, Vec2::new(b.width() * 0.68, b.height() * 0.74));
    let front = Rect::from_min_size(
        Pos2::new(b.left() + b.width() * 0.28, b.top() + b.height() * 0.24),
        Vec2::new(b.width() * 0.68, b.height() * 0.74),
    );
    painter.line_segment([back.left_top(), back.right_top()], st);
    painter.line_segment([back.left_top(), back.left_bottom()], st);
    painter.rect_stroke(front, CornerRadius::same(1), st, egui::StrokeKind::Inside);
}

/// Paints crisp scissors for Cut.
pub fn paint_cut_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.78));
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.5), color);
    let r = (s * 0.13).max(1.4);
    let h1 = Pos2::new(b.left() + r, b.top() + r + 1.0);
    let h2 = Pos2::new(b.left() + r, b.bottom() - r - 1.0);
    painter.circle_stroke(h1, r, st);
    painter.circle_stroke(h2, r, st);
    painter.line_segment([h1, Pos2::new(b.right(), b.bottom() - 1.0)], st);
    painter.line_segment([h2, Pos2::new(b.right(), b.top() + 1.0)], st);
}

/// Paints a clipboard for Paste.
pub fn paint_paste_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::new(s * 0.68, s * 0.80));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.5), color);
    let board = Rect::from_min_max(
        Pos2::new(b.left(), b.top() + b.height() * 0.16),
        b.max,
    );
    painter.rect_stroke(board, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let clip = Rect::from_min_max(
        Pos2::new(b.center().x - b.width() * 0.24, b.top()),
        Pos2::new(b.center().x + b.width() * 0.24, b.top() + b.height() * 0.24),
    );
    painter.rect_filled(clip, CornerRadius::same(1), color);
}

/// Paints a rename `I`-beam / cursor box glyph.
pub fn paint_rename_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::new(s * 0.78, s * 0.62));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.5), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let cx = b.center().x + b.width() * 0.14;
    painter.line_segment(
        [Pos2::new(cx, b.top() - 1.5), Pos2::new(cx, b.bottom() + 1.5)],
        st,
    );
}

/// Paints a magnifying glass search icon.
pub fn paint_search_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = Pos2::new(rect.center().x - s * 0.08, rect.center().y - s * 0.08);
    let r = s * 0.24;
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    painter.circle_stroke(c, r, st);
    painter.line_segment(
        [
            Pos2::new(c.x + r * 0.72, c.y + r * 0.72),
            Pos2::new(rect.center().x + s * 0.32, rect.center().y + s * 0.32),
        ],
        st,
    );
}

/// Paints a workspace layout grid icon (replaces `▤`).
pub fn paint_workspace_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.74));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.5), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    painter.line_segment(
        [
            Pos2::new(b.left(), b.top() + b.height() * 0.36),
            Pos2::new(b.right(), b.top() + b.height() * 0.36),
        ],
        st,
    );
    painter.line_segment(
        [
            Pos2::new(b.left() + b.width() * 0.38, b.top() + b.height() * 0.36),
            Pos2::new(b.left() + b.width() * 0.38, b.bottom()),
        ],
        st,
    );
}

/// Paints an up/down transfer arrows glyph.
pub fn paint_transfer_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.76));
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    let lx = b.left() + b.width() * 0.28;
    let rx = b.right() - b.width() * 0.28;
    let aw = b.width() * 0.20;
    let ah = b.height() * 0.24;
    painter.line_segment([Pos2::new(lx, b.top()), Pos2::new(lx, b.bottom())], st);
    painter.line_segment([Pos2::new(lx, b.top()), Pos2::new(lx - aw, b.top() + ah)], st);
    painter.line_segment([Pos2::new(lx, b.top()), Pos2::new(lx + aw, b.top() + ah)], st);
    painter.line_segment([Pos2::new(rx, b.top()), Pos2::new(rx, b.bottom())], st);
    painter.line_segment([Pos2::new(rx, b.bottom()), Pos2::new(rx - aw, b.bottom() - ah)], st);
    painter.line_segment([Pos2::new(rx, b.bottom()), Pos2::new(rx + aw, b.bottom() - ah)], st);
}

/// Paints a download/update arrow into tray glyph for the updater status pill.
pub fn paint_update_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.78));
    let st = Stroke::new((s * 0.12).clamp(1.1, 1.6), color);
    let cx = b.center().x;
    let tip_y = b.bottom() - b.height() * 0.26;
    painter.line_segment([Pos2::new(cx, b.top()), Pos2::new(cx, tip_y)], st);
    painter.line_segment(
        [Pos2::new(cx, tip_y), Pos2::new(cx - b.width() * 0.28, tip_y - b.height() * 0.26)],
        st,
    );
    painter.line_segment(
        [Pos2::new(cx, tip_y), Pos2::new(cx + b.width() * 0.28, tip_y - b.height() * 0.26)],
        st,
    );
    painter.line_segment(
        [Pos2::new(b.left(), b.bottom()), Pos2::new(b.right(), b.bottom())],
        st,
    );
}

/// Paints bidirectional compare arrows `⇄`.
pub fn paint_diff_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.78));
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    let ty = b.top() + b.height() * 0.28;
    let by = b.bottom() - b.height() * 0.28;
    let aw = b.width() * 0.22;
    let ah = b.height() * 0.18;
    painter.line_segment([Pos2::new(b.left(), ty), Pos2::new(b.right(), ty)], st);
    painter.line_segment([Pos2::new(b.right(), ty), Pos2::new(b.right() - aw, ty - ah)], st);
    painter.line_segment([Pos2::new(b.right(), ty), Pos2::new(b.right() - aw, ty + ah)], st);
    painter.line_segment([Pos2::new(b.left(), by), Pos2::new(b.right(), by)], st);
    painter.line_segment([Pos2::new(b.left(), by), Pos2::new(b.left() + aw, by - ah)], st);
    painter.line_segment([Pos2::new(b.left(), by), Pos2::new(b.left() + aw, by + ah)], st);
}

/// Paints sidebar collapse/expand chevron `«` / `»`.
pub fn paint_sidebar_toggle_icon(
    painter: &Painter,
    rect: Rect,
    collapsed: bool,
    color: Color32,
) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    let dir = if collapsed { 1.0_f32 } else { -1.0_f32 };
    let dx = s * 0.16 * dir;
    let dy = s * 0.24;
    for offset in [-s * 0.14, s * 0.12] {
        let cx = c.x + offset;
        painter.line_segment([Pos2::new(cx - dx, c.y - dy), Pos2::new(cx + dx, c.y)], st);
        painter.line_segment([Pos2::new(cx + dx, c.y), Pos2::new(cx - dx, c.y + dy)], st);
    }
}

/// Paints a sleek "This PC" monitor + stand glyph.
pub fn paint_this_pc_icon(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink((rect.width() * 0.10).max(1.0));
    let st = Stroke::new((r.width() * 0.11).clamp(1.1, 1.6), color);
    let screen = Rect::from_min_max(
        r.min,
        Pos2::new(r.right(), r.bottom() - r.height() * 0.24),
    );
    painter.rect_filled(screen, CornerRadius::same(2), with_alpha(color, 34));
    painter.rect_stroke(screen, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let cx = r.center().x;
    painter.line_segment(
        [
            Pos2::new(cx, screen.bottom()),
            Pos2::new(cx, r.bottom() - 1.0),
        ],
        st,
    );
    painter.line_segment(
        [
            Pos2::new(cx - r.width() * 0.26, r.bottom() - 1.0),
            Pos2::new(cx + r.width() * 0.26, r.bottom() - 1.0),
        ],
        st,
    );
}

/// Paints a network globe / connected nodes glyph.
pub fn paint_network_icon(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink((rect.width() * 0.10).max(1.0));
    let st = Stroke::new((r.width() * 0.10).clamp(1.0, 1.5), color);
    let c = r.center();
    let rad = r.width().min(r.height()) * 0.44;
    painter.circle_stroke(c, rad, st);
    painter.line_segment([Pos2::new(c.x - rad, c.y), Pos2::new(c.x + rad, c.y)], st);
    painter.line_segment([Pos2::new(c.x, c.y - rad), Pos2::new(c.x, c.y + rad)], st);
    painter.circle_stroke(c, rad * 0.48, st);
}

/// Paints a stacked NAS / server rack icon with status LEDs.
pub fn paint_server_icon(painter: &Painter, rect: Rect, color: Color32, p: &ThemePalette) {
    let r = rect.shrink((rect.width() * 0.08).max(1.0));
    let st = Stroke::new((r.width() * 0.09).clamp(1.0, 1.4), color);
    let half_h = (r.height() - 2.0) * 0.5;
    for i in 0..2 {
        let top = r.top() + i as f32 * (half_h + 2.0);
        let box_r = Rect::from_min_size(Pos2::new(r.left(), top), Vec2::new(r.width(), half_h));
        painter.rect_filled(box_r, CornerRadius::same(2), with_alpha(color, 36));
        painter.rect_stroke(box_r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
        painter.circle_filled(
            Pos2::new(box_r.left() + box_r.width() * 0.22, box_r.center().y),
            (half_h * 0.20).max(1.2),
            p.success,
        );
        painter.line_segment(
            [
                Pos2::new(box_r.left() + box_r.width() * 0.42, box_r.center().y),
                Pos2::new(box_r.right() - box_r.width() * 0.16, box_r.center().y),
            ],
            st,
        );
    }
}

/// Paints a stylized Linux / WSL distro emblem (`>_` inside a rounded terminal badge).
pub fn paint_linux_icon(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink((rect.width() * 0.08).max(1.0));
    let st = Stroke::new((r.width() * 0.10).clamp(1.0, 1.5), color);
    painter.rect_filled(r, CornerRadius::same(3), with_alpha(color, 32));
    painter.rect_stroke(r, CornerRadius::same(3), st, egui::StrokeKind::Inside);
    let c = r.center();
    let d = r.width() * 0.16;
    painter.line_segment(
        [Pos2::new(c.x - d * 1.4, c.y - d), Pos2::new(c.x - d * 0.3, c.y)],
        st,
    );
    painter.line_segment(
        [Pos2::new(c.x - d * 0.3, c.y), Pos2::new(c.x - d * 1.4, c.y + d)],
        st,
    );
    painter.line_segment(
        [
            Pos2::new(c.x + d * 0.2, c.y + d),
            Pos2::new(c.x + d * 1.5, c.y + d),
        ],
        st,
    );
}

/// Paints a disconnect / broken link glyph.
pub fn paint_disconnect_icon(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink((rect.width() * 0.16).max(1.5));
    let st = Stroke::new((r.width() * 0.13).clamp(1.1, 1.8), color);
    painter.line_segment([r.left_top(), r.right_bottom()], st);
    painter.line_segment([r.right_top(), r.left_bottom()], st);
}

/// Paints a crisp cloud outline badge for OneDrive cloud-only placeholder files.
pub fn paint_cloud_icon(painter: &Painter, rect: Rect, color: Color32) {
    let r = rect.shrink((rect.width() * 0.10).max(1.0));
    let st = Stroke::new((r.width() * 0.10).clamp(1.0, 1.4), color);
    let base_y = r.bottom() - r.height() * 0.22;
    painter.circle_stroke(
        Pos2::new(r.left() + r.width() * 0.32, base_y - r.height() * 0.16),
        r.height() * 0.22,
        st,
    );
    painter.circle_stroke(
        Pos2::new(r.left() + r.width() * 0.56, base_y - r.height() * 0.26),
        r.height() * 0.26,
        st,
    );
    painter.line_segment(
        [
            Pos2::new(r.left() + r.width() * 0.16, base_y),
            Pos2::new(r.right() - r.width() * 0.14, base_y),
        ],
        st,
    );
}

/// Paints a tiny corner shortcut arrow badge for symbolic links / junctions.
pub fn paint_symlink_arrow(painter: &Painter, rect: Rect, p: &ThemePalette) {
    let sz = (rect.width().min(rect.height()) * 0.42).clamp(6.0, 10.0);
    let box_r = Rect::from_min_size(Pos2::new(rect.left(), rect.bottom() - sz), Vec2::splat(sz));
    painter.rect_filled(box_r, CornerRadius::same(2), p.bg_elevated);
    painter.rect_stroke(
        box_r,
        CornerRadius::same(2),
        Stroke::new(0.8_f32, p.border_strong),
        egui::StrokeKind::Inside,
    );
    let st = Stroke::new(1.1_f32, p.accent);
    let a = Pos2::new(box_r.left() + 1.8, box_r.bottom() - 1.8);
    let b = Pos2::new(box_r.right() - 1.8, box_r.top() + 1.8);
    painter.line_segment([a, b], st);
    painter.line_segment([b, Pos2::new(b.x - sz * 0.38, b.y)], st);
    painter.line_segment([b, Pos2::new(b.x, b.y + sz * 0.38)], st);
}

/// Paints a 2x2 Power Tools grid/sparkle icon.
pub fn paint_tools_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.74));
    let st = Stroke::new((s * 0.10).clamp(1.1, 1.6), color);
    let cell = (b.width() - s * 0.14) * 0.5;
    for r in 0..2 {
        for c in 0..2 {
            let x = b.left() + c as f32 * (cell + s * 0.14);
            let y = b.top() + r as f32 * (cell + s * 0.14);
            let cr = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell));
            if r == 0 && c == 1 {
                painter.rect_filled(cr, CornerRadius::same(1), with_alpha(color, 180));
            } else {
                painter.rect_stroke(cr, CornerRadius::same(1), st, egui::StrokeKind::Inside);
            }
        }
    }
}

/// Paints descending sort bars icon.
pub fn paint_sort_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.76));
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    for (idx, frac) in [0.95_f32, 0.65, 0.38].iter().enumerate() {
        let y = b.top() + b.height() * (0.20 + idx as f32 * 0.30);
        painter.line_segment([Pos2::new(b.left(), y), Pos2::new(b.left() + b.width() * *frac, y)], st);
    }
}

/// Paints a treemap layout icon.
pub fn paint_treemap_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.76));
    let st = Stroke::new((s * 0.10).clamp(1.0, 1.5), color);
    painter.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Inside);
    let split_x = b.left() + b.width() * 0.52;
    let split_y = b.top() + b.height() * 0.50;
    painter.line_segment([Pos2::new(split_x, b.top()), Pos2::new(split_x, b.bottom())], st);
    painter.line_segment([Pos2::new(split_x, split_y), Pos2::new(b.right(), split_y)], st);
}

/// Paints a Quick Look expand/maximize corners icon.
pub fn paint_maximize_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let b = Rect::from_center_size(rect.center(), Vec2::splat(s * 0.74));
    let st = Stroke::new((s * 0.11).clamp(1.1, 1.6), color);
    let d = b.width() * 0.34;
    painter.line_segment([b.left_top(), Pos2::new(b.left() + d, b.top())], st);
    painter.line_segment([b.left_top(), Pos2::new(b.left(), b.top() + d)], st);
    painter.line_segment([b.right_bottom(), Pos2::new(b.right() - d, b.bottom())], st);
    painter.line_segment([b.right_bottom(), Pos2::new(b.right(), b.bottom() - d)], st);
}

/// Paints a left chevron icon (`<`).
pub fn paint_chevron_left_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let st = Stroke::new((s * 0.12).clamp(1.2, 1.8), color);
    let dx = s * 0.16;
    let dy = s * 0.28;
    painter.line_segment([Pos2::new(c.x + dx, c.y - dy), Pos2::new(c.x - dx, c.y)], st);
    painter.line_segment([Pos2::new(c.x - dx, c.y), Pos2::new(c.x + dx, c.y + dy)], st);
}

/// Allocates a crisp interactive icon-only button with consistent hover/disabled styling.
pub fn icon_button(
    ui: &mut egui::Ui,
    size: Vec2,
    enabled: bool,
    active: bool,
    p: &ThemePalette,
    paint_fn: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let btn_r = CornerRadius::same(p.btn_radius().min(7));
    let fill = if active {
        p.bg_selected
    } else if enabled && resp.hovered() {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, p.accent)
    } else if enabled && resp.hovered() {
        Stroke::new(1.0_f32, p.border)
    } else {
        Stroke::NONE
    };
    if fill != Color32::TRANSPARENT || stroke != Stroke::NONE {
        ui.painter().rect_filled(rect, btn_r, fill);
        if stroke != Stroke::NONE {
            ui.painter()
                .rect_stroke(rect, btn_r, stroke, egui::StrokeKind::Inside);
        }
    }
    let icon_color = if !enabled {
        with_alpha(p.text_muted, 110)
    } else if active || resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat((size.x.min(size.y) * 0.62).max(12.0)));
    paint_fn(ui.painter(), icon_rect, icon_color);
    resp
}

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}
