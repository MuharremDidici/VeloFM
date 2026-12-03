use crate::ui::theme::{contrast_fg, with_alpha, ThemePalette};
use egui::{
    Align, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense, Stroke,
    TextEdit, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
    SubtleAccent,
}

/// Renders a refined modern button with consistent height, padding, hover feedback,
/// and muted disabled state instead of washed-out native egui widgets.
pub fn modern_button(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    p: &ThemePalette,
) -> Response {
    modern_button_sized(ui, label, variant, enabled, 32.0, 14.0, 13.0, p)
}

/// Compact pill-height modern button (`26px` height) for inline rows & toolbars.
pub fn modern_button_small(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    p: &ThemePalette,
) -> Response {
    modern_button_sized(ui, label, variant, enabled, 26.0, 10.0, 12.0, p)
}

#[allow(clippy::too_many_arguments)]
fn modern_button_sized(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    height: f32,
    pad_x: f32,
    font_size: f32,
    p: &ThemePalette,
) -> Response {
    let font_id = egui::FontId::proportional(font_size);
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, Color32::PLACEHOLDER);
    let desired = Vec2::new((text_galley.size().x + pad_x * 2.0).max(56.0), height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let hovered = enabled && resp.hovered();
    let active = enabled && resp.is_pointer_button_down_on();
    let radius = CornerRadius::same(p.btn_radius());

    let (fill, fg, stroke) = if !enabled {
        match variant {
            ButtonVariant::Ghost => (Color32::TRANSPARENT, p.text_muted, Stroke::NONE),
            _ => (
                with_alpha(p.bg_hover, 135),
                p.text_muted,
                Stroke::new(1.0_f32, with_alpha(p.border, 80)),
            ),
        }
    } else {
        match variant {
            ButtonVariant::Primary => {
                let bg = if active {
                    with_alpha(p.accent, 230)
                } else if hovered {
                    p.accent_hover
                } else {
                    p.accent
                };
                (bg, contrast_fg(bg), Stroke::NONE)
            }
            ButtonVariant::Secondary => {
                let bg = if active {
                    p.bg_selected
                } else if hovered {
                    p.bg_hover
                } else {
                    p.bg_elevated
                };
                let brd = if hovered {
                    Stroke::new(1.0_f32, with_alpha(p.accent, 180))
                } else {
                    p.control_stroke()
                };
                (bg, p.text_primary, brd)
            }
            ButtonVariant::Ghost => {
                let bg = if active {
                    p.bg_selected
                } else if hovered {
                    with_alpha(p.bg_hover, 190)
                } else {
                    Color32::TRANSPARENT
                };
                (bg, p.text_secondary, Stroke::NONE)
            }
            ButtonVariant::Danger => {
                let bg = if active {
                    p.error
                } else if hovered {
                    with_alpha(p.error, 46)
                } else {
                    with_alpha(p.error, 26)
                };
                let fg_col = if active {
                    contrast_fg(p.error)
                } else {
                    p.error
                };
                (bg, fg_col, Stroke::new(1.0_f32, with_alpha(p.error, 130)))
            }
            ButtonVariant::SubtleAccent => {
                let bg = if active {
                    with_alpha(p.accent, 64)
                } else if hovered {
                    with_alpha(p.accent, 44)
                } else {
                    with_alpha(p.accent, 28)
                };
                (
                    bg,
                    p.accent,
                    Stroke::new(1.0_f32, with_alpha(p.accent, 110)),
                )
            }
        }
    };

    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, fill);
    }
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
    }
    let text_pos = Pos2::new(
        rect.center().x - text_galley.size().x * 0.5,
        rect.center().y - text_galley.size().y * 0.5,
    );
    painter.galley(text_pos, text_galley, fg);
    resp
}

/// Full-width modern row with a clean right-aligned pill toggle switch (`38x20`).
pub fn toggle_switch(ui: &mut Ui, value: &mut bool, label: &str, p: &ThemePalette) -> Response {
    let row_w = ui.available_width().max(180.0);
    let row_h = 30.0_f32;
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *value = !*value;
    }

    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(
            row_rect,
            CornerRadius::same(p.btn_radius()),
            with_alpha(p.bg_hover, 115),
        );
    }

    let text_galley = painter.layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(13.0),
        p.text_primary,
    );
    painter.galley(
        Pos2::new(row_rect.left() + 8.0, row_rect.center().y - text_galley.size().y * 0.5),
        text_galley,
        p.text_primary,
    );

    let track_w = 38.0_f32;
    let track_h = 20.0_f32;
    let track_rect = Rect::from_min_size(
        Pos2::new(row_rect.right() - track_w - 8.0, row_rect.center().y - track_h * 0.5),
        Vec2::new(track_w, track_h),
    );
    paint_toggle_pill(painter, track_rect, *value, p);

    resp
}

/// Compact pill toggle switch (`38x20`) without a full-width label row,
/// safe to place inside horizontal flex layouts and narrow right-hand slots.
pub fn toggle_switch_only(ui: &mut Ui, value: &mut bool, p: &ThemePalette) -> Response {
    let track_w = 38.0_f32;
    let track_h = 20.0_f32;
    let (track_rect, resp) = ui.allocate_exact_size(Vec2::new(track_w, track_h), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *value = !*value;
    }
    paint_toggle_pill(ui.painter(), track_rect, *value, p);
    resp
}

fn paint_toggle_pill(painter: &egui::Painter, track_rect: Rect, value: bool, p: &ThemePalette) {
    let track_fill = if value { p.accent } else { p.bg_recessed };
    painter.rect_filled(track_rect, CornerRadius::same(10), track_fill);
    if !value {
        painter.rect_stroke(
            track_rect,
            CornerRadius::same(10),
            p.control_stroke(),
            egui::StrokeKind::Inside,
        );
    }
    let thumb_x = if value {
        track_rect.right() - 10.0
    } else {
        track_rect.left() + 10.0
    };
    let thumb_col = if value {
        contrast_fg(p.accent)
    } else {
        p.text_secondary
    };
    painter.circle_filled(Pos2::new(thumb_x, track_rect.center().y), 7.0, thumb_col);
}

/// Recessed pill container with elevated sliding active segment.
/// Returns `true` when the active item changed.
pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    items: &[(T, &str)],
    active: &mut T,
    full_width: bool,
    p: &ThemePalette,
) -> bool {
    let mut changed = false;
    let count = items.len().max(1);
    let font = egui::FontId::proportional(12.5);
    let galleys: Vec<std::sync::Arc<egui::Galley>> = items
        .iter()
        .map(|(_, lbl)| {
            ui.painter()
                .layout_no_wrap((*lbl).to_string(), font.clone(), Color32::PLACEHOLDER)
        })
        .collect();
    let outer_w = if full_width {
        ui.available_width().max(220.0)
    } else {
        galleys.iter().fold(12.0, |acc, g| acc + g.size().x + 26.0)
    };
    let seg_h = 34.0_f32;
    let pad = 3.0_f32;
    let outer_r = CornerRadius::same(p.pill_radius().saturating_add(2));
    let inner_r = CornerRadius::same(p.pill_radius());

    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(outer_w, seg_h), Sense::hover());
    ui.painter().rect_filled(outer_rect, outer_r, p.bg_recessed);
    ui.painter().rect_stroke(
        outer_rect,
        outer_r,
        Stroke::new(1.0_f32, with_alpha(p.border, 90)),
        egui::StrokeKind::Inside,
    );

    let inner_w = (outer_rect.width() - pad * 2.0 - (count as f32 - 1.0) * 3.0).max(40.0);
    let seg_w = inner_w / count as f32;
    for (idx, (val, label)) in items.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(
                outer_rect.left() + pad + idx as f32 * (seg_w + 3.0),
                outer_rect.top() + pad,
            ),
            Vec2::new(seg_w, seg_h - pad * 2.0),
        );
        let seg_resp = ui.interact(
            seg_rect,
            ui.id().with(("velofm_seg", idx, *label)),
            Sense::click(),
        );
        if seg_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let is_active = *active == *val;
        if is_active {
            ui.painter().rect_filled(seg_rect, inner_r, p.bg_elevated);
            ui.painter().rect_stroke(
                seg_rect,
                inner_r,
                Stroke::new(1.0_f32, with_alpha(p.accent, 140)),
                egui::StrokeKind::Inside,
            );
        } else if seg_resp.hovered() {
            ui.painter()
                .rect_filled(seg_rect, inner_r, with_alpha(p.bg_hover, 140));
        }

        let fg = if is_active {
            p.text_primary
        } else {
            p.text_secondary
        };
        let g = std::sync::Arc::clone(&galleys[idx]);
        let text_pos = Pos2::new(
            seg_rect.center().x - g.size().x * 0.5,
            seg_rect.center().y - g.size().y * 0.5,
        );
        ui.painter().galley(text_pos, g, fg);

        if seg_resp.clicked() && !is_active {
            *active = *val;
            changed = true;
        }
    }
    changed
}

/// Padded rounded single-line text input with subtle surface contrast and accent focus ring.
pub fn modern_text_edit(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    password: bool,
    p: &ThemePalette,
) -> Response {
    let radius = CornerRadius::same(p.input_radius());
    let target_w = if width.is_finite() {
        width
    } else {
        ui.available_width().max(120.0)
    };
    let mut inner_resp: Option<Response> = None;

    let frame = Frame::new()
        .fill(p.bg_recessed)
        .stroke(Stroke::NONE)
        .corner_radius(radius)
        .inner_margin(Margin::symmetric(10, 7));

    let outer = frame.show(ui, |ui| {
        ui.set_width((target_w - 20.0).max(40.0));
        let te = TextEdit::singleline(value)
            .hint_text(hint)
            .password(password)
            .frame(false)
            .desired_width(f32::INFINITY);
        inner_resp = Some(ui.add(te));
    });

    let outer_rect = outer.response.rect;
    let outer_hovered = outer.response.hovered();
    let resp = inner_resp.unwrap_or(outer.response);
    let stroke = if resp.has_focus() {
        Stroke::new(1.5_f32, p.accent)
    } else if resp.hovered() || outer_hovered {
        Stroke::new(1.0_f32, with_alpha(p.accent, 130))
    } else {
        p.control_stroke()
    };
    ui.painter()
        .rect_stroke(outer_rect, radius, stroke, egui::StrokeKind::Inside);
    resp
}

/// Full-width modern surface card (`bg_secondary` on modal canvas) that never shrink-wraps.
pub fn full_width_card(
    ui: &mut Ui,
    title: Option<&str>,
    p: &ThemePalette,
    add_contents: impl FnOnce(&mut Ui),
) {
    let radius = CornerRadius::same(p.card_radius());
    let frame = Frame::new()
        .fill(p.bg_secondary)
        .stroke(p.card_stroke())
        .corner_radius(radius)
        .inner_margin(Margin::same(14));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        if let Some(heading) = title {
            ui.label(
                RichText::new(heading)
                    .size(12.5)
                    .strong()
                    .color(p.text_secondary),
            );
            ui.add_space(6.0);
        }
        add_contents(ui);
    });
}

/// Custom modal hero header replacing egui's default window chrome (`title_bar(false)`).
pub fn modal_hero_header(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    paint_icon: impl FnOnce(&egui::Painter, Rect, Color32),
    right_extra: impl FnOnce(&mut Ui),
    p: &ThemePalette,
    close_now: &mut bool,
) {
    Frame::new()
        .fill(p.bg_elevated)
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (icon_box, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_box,
                    CornerRadius::same(p.btn_radius().saturating_add(2)),
                    with_alpha(p.accent, 28),
                );
                paint_icon(ui.painter(), icon_box.shrink(8.0), p.accent);

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(title)
                            .size(16.5)
                            .strong()
                            .color(p.text_primary),
                    );
                    if let Some(sub) = subtitle {
                        ui.label(RichText::new(sub).size(12.0).color(p.text_muted));
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (close_r, close_resp) =
                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    if close_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(
                            close_r,
                            CornerRadius::same(8),
                            with_alpha(p.error, 32),
                        );
                    }
                    let stroke_col = if close_resp.hovered() {
                        p.error
                    } else {
                        p.text_secondary
                    };
                    let c = close_r.center();
                    let d = 5.0_f32;
                    ui.painter().line_segment(
                        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                        Stroke::new(1.6_f32, stroke_col),
                    );
                    ui.painter().line_segment(
                        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                        Stroke::new(1.6_f32, stroke_col),
                    );
                    if close_resp.clicked() {
                        *close_now = true;
                    }

                    right_extra(ui);
                });
            });
        });

    let avail = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            Pos2::new(avail.left(), avail.top()),
            Pos2::new(avail.right(), avail.top()),
        ],
        Stroke::new(1.0_f32, with_alpha(p.border, 120)),
    );
}

/// Docked bottom action footer bar with left/right clusters and clean 1px top separator.
pub fn modal_footer_bar(
    ui: &mut Ui,
    p: &ThemePalette,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let avail = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            Pos2::new(avail.left(), avail.top()),
            Pos2::new(avail.right(), avail.top()),
        ],
        Stroke::new(1.0_f32, with_alpha(p.border, 120)),
    );

    let r = CornerRadius {
        nw: 0,
        ne: 0,
        sw: p.modal_radius(),
        se: p.modal_radius(),
    };
    Frame::new()
        .fill(p.bg_secondary)
        .corner_radius(r)
        .inner_margin(Margin::symmetric(18, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                left(ui);
                let rem_w = ui.available_width().max(1.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(rem_w, 32.0),
                    egui::Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        right(ui);
                    },
                );
            });
        });
}

/// Soft modern pill chip for file color tags (colored circle dot + label, borderless when inactive).
pub fn tag_pill_chip(
    ui: &mut Ui,
    color: Color32,
    label: &str,
    selected: bool,
    p: &ThemePalette,
) -> Response {
    let font = egui::FontId::proportional(12.0);
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let desired = Vec2::new(text_galley.size().x + 30.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let bg = if selected {
        with_alpha(color, 54)
    } else if resp.hovered() {
        with_alpha(color, 34)
    } else {
        p.bg_elevated
    };
    let brd = if selected {
        Stroke::new(1.5_f32, color)
    } else if resp.hovered() {
        Stroke::new(1.0_f32, with_alpha(color, 150))
    } else {
        p.control_stroke()
    };

    ui.painter().rect_filled(rect, CornerRadius::same(13), bg);
    ui.painter()
        .rect_stroke(rect, CornerRadius::same(13), brd, egui::StrokeKind::Inside);

    ui.painter()
        .circle_filled(Pos2::new(rect.left() + 12.0, rect.center().y), 4.5, color);

    let fg = if selected {
        p.text_primary
    } else {
        p.text_secondary
    };
    ui.painter().galley(
        Pos2::new(rect.left() + 21.0, rect.center().y - text_galley.size().y * 0.5),
        text_galley,
        fg,
    );
    resp
}

/// Readable attribute toggle tile (`[R] Salt Okunur`) with an inline switch indicator.
pub fn attribute_toggle_card(
    ui: &mut Ui,
    value: &mut bool,
    code: &str,
    label: &str,
    p: &ThemePalette,
) -> Response {
    let w = ui.available_width().max(150.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *value = !*value;
    }

    let radius = CornerRadius::same(p.btn_radius());
    let bg = if *value {
        with_alpha(p.accent, 28)
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    let brd = if *value {
        Stroke::new(1.0_f32, with_alpha(p.accent, 175))
    } else {
        p.control_stroke()
    };
    ui.painter().rect_filled(rect, radius, bg);
    ui.painter()
        .rect_stroke(rect, radius, brd, egui::StrokeKind::Inside);

    let code_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 8.0, rect.center().y - 10.0),
        Vec2::new(20.0, 20.0),
    );
    ui.painter().rect_filled(
        code_rect,
        CornerRadius::same(5),
        if *value { p.accent } else { p.bg_recessed },
    );
    let code_fg = if *value {
        contrast_fg(p.accent)
    } else {
        p.text_muted
    };
    let cg = ui
        .painter()
        .layout_no_wrap(code.to_string(), egui::FontId::monospace(11.0), code_fg);
    ui.painter().galley(
        Pos2::new(
            code_rect.center().x - cg.size().x * 0.5,
            code_rect.center().y - cg.size().y * 0.5,
        ),
        cg,
        code_fg,
    );

    let lg = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(12.5),
        p.text_primary,
    );
    ui.painter().galley(
        Pos2::new(code_rect.right() + 8.0, rect.center().y - lg.size().y * 0.5),
        lg,
        p.text_primary,
    );

    let dot_col = if *value { p.accent } else { p.border_strong };
    ui.painter()
        .circle_filled(Pos2::new(rect.right() - 14.0, rect.center().y), 4.0, dot_col);
    resp
}

/// Embedded 256x256 PNG bytes of the VeloFM application icon.
pub const VELOFM_BRAND_ICON_PNG: &[u8] = include_bytes!("../../assets/velofm_icon_256.png");

/// Embedded multi-resolution Windows `.ico` bytes (32bpp DIBs 16..128 + 256px PNG).
pub const VELOFM_BRAND_ICON_ICO: &[u8] = include_bytes!("../../assets/velofm.ico");

/// Loads and caches the crisp 256x256 VeloFM brand icon as an `egui::TextureHandle`.
pub fn brand_icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let cache_id = egui::Id::new("velofm_brand_icon_texture_v1");
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(cache_id)) {
        return cached;
    }
    let decoded = image::load_from_memory(VELOFM_BRAND_ICON_PNG)
        .ok()
        .map(|img| {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ctx.load_texture(
                "velofm_brand_icon",
                color_img,
                egui::TextureOptions::LINEAR,
            )
        });
    ctx.data_mut(|d| d.insert_temp(cache_id, decoded.clone()));
    decoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_icon_assets_are_valid_multi_res_ico_and_transparent_png() {
        let ico_bytes = VELOFM_BRAND_ICON_ICO;
        assert!(ico_bytes.len() > 1024);
        assert_eq!(&ico_bytes[0..4], &[0x00, 0x00, 0x01, 0x00]);
        let frame_count = u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]) as usize;
        assert!(frame_count >= 6, "expected >= 6 ICO frames, got {frame_count}");

        for i in 0..frame_count {
            let entry_off = 6 + i * 16;
            let w_raw = ico_bytes[entry_off];
            let planes = u16::from_le_bytes([ico_bytes[entry_off + 4], ico_bytes[entry_off + 5]]);
            let bpp = u16::from_le_bytes([ico_bytes[entry_off + 6], ico_bytes[entry_off + 7]]);
            let size = u32::from_le_bytes(ico_bytes[entry_off + 8..entry_off + 12].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(ico_bytes[entry_off + 12..entry_off + 16].try_into().unwrap()) as usize;
            assert_eq!(planes, 1, "ICO entry {i} must declare 1 color plane");
            assert_eq!(bpp, 32, "ICO entry {i} must declare 32bpp");
            assert!(offset + size <= ico_bytes.len());
            if w_raw == 0 {
                // 256x256 frame is PNG-encoded
                assert_eq!(&ico_bytes[offset..offset + 4], b"\x89PNG");
            } else {
                // <256x256 frames are standard uncompressed BITMAPINFOHEADER DIBs
                assert_eq!(&ico_bytes[offset..offset + 4], &40u32.to_le_bytes());
            }
        }

        let img = image::load_from_memory(VELOFM_BRAND_ICON_PNG).expect("valid 256px icon PNG");
        let rgba = img.to_rgba8();
        assert_eq!(rgba.width(), 256);
        assert_eq!(rgba.height(), 256);
        assert_eq!(rgba.get_pixel(0, 0).0[3], 0, "corners must be transparent");
    }
}
