use crate::model::{
    format_bytes, tr, ArchiveEntry, Language, PreviewContent, PreviewData, PreviewStyledLine,
};
use crate::ui::icons::{
    icon_button, paint_chevron_left_icon, paint_folder_icon, paint_maximize_icon, paint_nav_icon,
    paint_preview_icon, NavIconKind,
};
use crate::ui::theme::{with_alpha, ThemePalette};
use crate::ui::widgets::{full_width_card, modal_hero_header, modern_button_small, ButtonVariant};
use crate::ui::{UiAction, UiContextSnapshot};
use egui::{
    text::LayoutJob, Align, Color32, ColorImage, CornerRadius, FontFamily, FontId, Id, Key,
    Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextFormat, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use std::path::{Path, PathBuf};

fn contrast_fg(bg: Color32) -> Color32 {
    let lum = 0.2126 * (bg.r() as f32 / 255.0)
        + 0.7152 * (bg.g() as f32 / 255.0)
        + 0.0722 * (bg.b() as f32 / 255.0);
    if lum > 0.45 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

#[derive(Clone)]
struct CachedPreviewTexture {
    path: PathBuf,
    width: usize,
    height: usize,
    handle: TextureHandle,
}

#[derive(Clone, Copy)]
struct ImageViewState {
    fit_to_panel: bool,
    zoom: f32,
}

impl Default for ImageViewState {
    fn default() -> Self {
        Self {
            fit_to_panel: true,
            zoom: 1.0,
        }
    }
}

#[derive(Clone, Copy)]
struct MarkdownModeState {
    rendered: bool,
    last_config_rendered: bool,
}

fn clear_preview_tex_cache(ctx: &egui::Context) {
    let tex_cache_id = Id::new("velofm_preview_tex_cache");
    ctx.data_mut(|d| {
        d.remove_temp::<Option<CachedPreviewTexture>>(tex_cache_id);
    });
}

/// Renders the dockable right-hand preview pane.
pub fn render_preview_panel(
    ui: &mut egui::Ui,
    preview: Option<&PreviewData>,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let palette = snap.palette;
    let lang = snap.lang;

    if preview.is_none_or(|d| !matches!(d.content, PreviewContent::Image { .. })) {
        clear_preview_tex_cache(ui.ctx());
    }

    ui.vertical(|ui| {
        // Panel Title Bar
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(lang, "preview.title"))
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if icon_button(
                    ui,
                    Vec2::splat(22.0),
                    true,
                    false,
                    palette,
                    |painter, r, col| paint_nav_icon(painter, r, NavIconKind::Close, col),
                )
                .on_hover_text(tr(lang, "modal.close"))
                .clicked()
                {
                    actions.push(UiAction::TogglePreview);
                }
                if let Some(data) = preview {
                    if icon_button(
                        ui,
                        Vec2::splat(22.0),
                        true,
                        false,
                        palette,
                        paint_maximize_icon,
                    )
                    .on_hover_text(tr(lang, "action.quick_look"))
                    .clicked()
                    {
                        actions.push(UiAction::ToggleQuickLook(Some(data.path.clone())));
                    }
                }
            });
        });
        ui.separator();

        match preview {
            None => {
                render_empty_preview(ui, lang, palette);
            }
            Some(data) => {
                render_preview_body(ui, data, snap, &mut actions, false);
            }
        }
    });

    actions
}

/// Renders the floating Spacebar Quick Look modal.
pub fn render_quick_look_modal(
    ctx: &egui::Context,
    preview: Option<&PreviewData>,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let palette = snap.palette;
    let lang = snap.lang;

    if preview.is_none_or(|d| !matches!(d.content, PreviewContent::Image { .. })) {
        clear_preview_tex_cache(ctx);
    }

    // Close on Escape or Space; navigate on Left/Right (when no text widget has focus)
    let wants_kb = ctx.wants_keyboard_input();
    let (close_shortcut, prev_shortcut, next_shortcut) = ctx.input(|i| {
        (
            i.key_pressed(Key::Escape) || (!wants_kb && i.key_pressed(Key::Space)),
            !wants_kb && i.key_pressed(Key::ArrowLeft),
            !wants_kb && i.key_pressed(Key::ArrowRight),
        )
    });
    if close_shortcut {
        actions.push(UiAction::CloseModal);
        return actions;
    }
    if prev_shortcut {
        actions.push(UiAction::QuickLookPrev);
    } else if next_shortcut {
        actions.push(UiAction::QuickLookNext);
    }

    let screen = ctx.screen_rect();
    let modal_size = Vec2::new(
        (screen.width() * 0.80).clamp(520.0, 1080.0),
        (screen.height() * 0.80).clamp(400.0, 820.0),
    );

    // Dimmed backdrop
    egui::Area::new(Id::new("velofm_quick_look_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(150));
            if resp.clicked() {
                actions.push(UiAction::CloseModal);
            }
        });

    let title = preview
        .and_then(|p| p.path.file_name())
        .map(|n| format!("{} — {}", tr(lang, "action.quick_look"), n.to_string_lossy()))
        .unwrap_or_else(|| tr(lang, "action.quick_look").to_string());

    let mut open = true;
    egui::Window::new(title.clone())
        .id(Id::new("velofm_quick_look_window"))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .fixed_size(modal_size)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(palette.bg_elevated)
                .stroke(Stroke::new(1.2_f32, palette.border_strong))
                .corner_radius(CornerRadius::same(palette.card_radius().min(12)))
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            let mut close_now = false;
            modal_hero_header(
                ui,
                &title,
                None,
                paint_preview_icon,
                |_| {},
                palette,
                &mut close_now,
            );
            if close_now {
                open = false;
            }
            ui.add_space(6.0);
            match preview {
                None => render_empty_preview(ui, lang, palette),
                Some(data) => render_preview_body(ui, data, snap, &mut actions, true),
            }
        });

    if !open {
        actions.push(UiAction::CloseModal);
    }

    actions
}

fn render_empty_preview(ui: &mut Ui, lang: Language, palette: &ThemePalette) {
    ui.centered_and_justified(|ui| {
        ui.label(
            RichText::new(tr(lang, "preview.empty"))
                .color(palette.text_muted)
                .italics(),
        );
    });
}

fn render_preview_body(
    ui: &mut Ui,
    data: &PreviewData,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    is_quick_look: bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let is_dir = matches!(data.content, PreviewContent::DirectorySummary { .. });

    let file_name = data
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| data.path.display().to_string());

    let ext = data
        .path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    // Header Card
    full_width_card(ui, None, palette, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(&file_name)
                            .strong()
                            .size(snap.density.font_size() + 1.0)
                            .color(palette.text_primary),
                    )
                    .truncate(),
                );
                if !ext.is_empty() && !is_dir {
                    let upper = ext.to_ascii_uppercase();
                    badge_pill(ui, &upper, palette.accent, contrast_fg(palette.accent));
                }
                if data.file_size > 0 {
                    ui.label(
                        RichText::new(format_bytes(data.file_size))
                            .small()
                            .color(palette.text_secondary),
                    );
                }
            });

            let path_str = data.path.display().to_string();
            ui.add(
                egui::Label::new(
                    RichText::new(&path_str)
                        .small()
                        .monospace()
                        .color(palette.text_muted),
                )
                .truncate(),
            )
            .on_hover_text(&path_str);

            ui.add_space(4.0);
            // Wrapping action bar with vector prev/next and modern buttons
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                if is_quick_look {
                    if icon_button(
                        ui,
                        Vec2::splat(22.0),
                        true,
                        false,
                        palette,
                        paint_chevron_left_icon,
                    )
                    .on_hover_text(tr(lang, "nav.back"))
                    .clicked()
                    {
                        actions.push(UiAction::QuickLookPrev);
                    }
                    if icon_button(
                        ui,
                        Vec2::splat(22.0),
                        true,
                        false,
                        palette,
                        |painter, r, col| paint_nav_icon(painter, r, NavIconKind::ChevronRight, col),
                    )
                    .on_hover_text(tr(lang, "nav.forward"))
                    .clicked()
                    {
                        actions.push(UiAction::QuickLookNext);
                    }
                }
                if modern_button_small(
                    ui,
                    tr(lang, "action.open"),
                    ButtonVariant::SubtleAccent,
                    true,
                    palette,
                )
                .on_hover_text(format!("{} (Enter)", tr(lang, "action.open")))
                .clicked()
                {
                    actions.push(UiAction::OpenEntry {
                        pane_id: snap.active_pane,
                        path: data.path.clone(),
                    });
                }
                if modern_button_small(
                    ui,
                    tr(lang, "action.copy_path"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .on_hover_text(format!("{} (Ctrl+Shift+C)", tr(lang, "action.copy_path")))
                .clicked()
                {
                    ui.ctx().copy_text(path_str);
                    actions.push(UiAction::CopyPathText(vec![data.path.clone()]));
                }
                if !is_dir
                    && modern_button_small(
                        ui,
                        "#",
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .on_hover_text(tr(lang, "props.compute_hashes"))
                    .clicked()
                {
                    actions.push(UiAction::ShowProperties(data.path.clone()));
                    actions.push(UiAction::ComputeHashes(data.path.clone()));
                }
                if !is_quick_look
                    && modern_button_small(
                        ui,
                        tr(lang, "action.properties"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .on_hover_text(format!("{} (Alt+Enter)", tr(lang, "action.properties")))
                    .clicked()
                {
                    actions.push(UiAction::ShowProperties(data.path.clone()));
                }
            });
    });

    ui.add_space(6.0);

    // Content body
    match &data.content {
        PreviewContent::Empty => {
            if data.path.as_os_str().is_empty() {
                render_empty_preview(ui, lang, palette);
            } else {
                full_width_card(ui, None, palette, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "preview.unsupported_binary"))
                            .strong()
                            .color(palette.text_secondary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "{}: {}  •  {}: {}",
                            tr(lang, "col.name"),
                            file_name,
                            tr(lang, "props.size"),
                            format_bytes(data.file_size),
                        ))
                        .small()
                        .color(palette.text_muted),
                    );
                });
            }
        }
        PreviewContent::SyntaxText {
            language,
            lines,
            total_lines,
            truncated,
        } => {
            let is_markdown =
                ext == "md" || ext == "markdown" || language.eq_ignore_ascii_case("markdown");
            render_syntax_or_markdown(
                ui,
                &data.path,
                language,
                lines,
                *total_lines,
                *truncated,
                is_markdown,
                snap,
            );
        }
        PreviewContent::Image {
            width,
            height,
            orig_width,
            orig_height,
            rgba,
        } => {
            render_image_preview(ui, &data.path, *width, *height, *orig_width, *orig_height, rgba, snap);
        }
        PreviewContent::HexDump { rows, truncated } => {
            render_hex_preview(ui, rows, *truncated, snap);
        }
        PreviewContent::ArchiveSummary { entries } => {
            render_archive_preview(ui, &data.path, entries, snap, actions);
        }
        PreviewContent::DirectorySummary {
            item_count,
            dir_count,
            file_count,
            total_bytes,
        } => {
            render_dir_summary(
                ui,
                *item_count,
                *dir_count,
                *file_count,
                *total_bytes,
                snap,
            );
        }
        PreviewContent::Error(err) => {
            let display_err = if err == "__CLOUD_ONLY__" {
                tr(lang, "preview.cloud_placeholder")
            } else {
                err.as_str()
            };
            crate::ui::widgets::full_width_card(ui, None, palette, |ui| {
                ui.label(RichText::new(display_err).color(palette.error));
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_syntax_or_markdown(
    ui: &mut Ui,
    path: &Path,
    language: &str,
    lines: &[PreviewStyledLine],
    total_lines: usize,
    truncated: bool,
    is_markdown: bool,
    snap: &UiContextSnapshot<'_>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let md_mode_id = Id::new("velofm_preview_md_rendered_state");
    let cfg_md = snap.config.preview_markdown_rendered;
    let mut md_state = if is_markdown {
        let mut st = ui
            .ctx()
            .data(|d| d.get_temp::<MarkdownModeState>(md_mode_id))
            .unwrap_or(MarkdownModeState {
                rendered: cfg_md,
                last_config_rendered: cfg_md,
            });
        if st.last_config_rendered != cfg_md {
            st.rendered = cfg_md;
            st.last_config_rendered = cfg_md;
            ui.ctx().data_mut(|d| d.insert_temp(md_mode_id, st));
        }
        st
    } else {
        MarkdownModeState {
            rendered: false,
            last_config_rendered: cfg_md,
        }
    };

    ui.horizontal(|ui| {
        badge_pill(ui, language, palette.info, contrast_fg(palette.info));
        ui.label(
            RichText::new(format!(
                "{} / {} {}",
                lines.len(),
                total_lines,
                tr(lang, "preview.lines")
            ))
            .small()
            .color(palette.text_secondary),
        );
        if truncated {
            let trunc_lbl = match lang {
                Language::En => "Truncated",
                Language::Tr => "Kırpıldı",
            };
            badge_pill(
                ui,
                trunc_lbl,
                palette.warning,
                contrast_fg(palette.warning),
            );
        }
        if is_markdown {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let label = if md_state.rendered {
                    match lang {
                        Language::En => "Source",
                        Language::Tr => "Kaynak",
                    }
                } else {
                    match lang {
                        Language::En => "Rendered",
                        Language::Tr => "Biçimli",
                    }
                };
                if modern_button_small(
                    ui,
                    label,
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    md_state.rendered = !md_state.rendered;
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(md_mode_id, md_state));
                }
            });
        }
    });

    ui.add_space(4.0);

    egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            if is_markdown && md_state.rendered {
                render_markdown_lines(ui, lines, snap);
            } else {
                render_code_lines(ui, path, lines, snap);
            }
        });
}

fn render_code_lines(
    ui: &mut Ui,
    path: &Path,
    lines: &[PreviewStyledLine],
    snap: &UiContextSnapshot<'_>,
) {
    let palette = snap.palette;
    let gutter_digits = lines.len().max(1).to_string().len().max(3);
    let mono_size = (12.0 * snap.config.font_scale).clamp(10.0, 18.0);
    let mono_font = FontId::new(mono_size, FontFamily::Monospace);
    let row_h = (mono_size * 1.42).max(15.0);

    ScrollArea::both()
        .id_salt(("velofm_code_scroll", path))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, lines.len(), |ui, row_range| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.spacing_mut().item_spacing.y = 0.0;

            for idx in row_range {
                let line = &lines[idx];
                let mut job = LayoutJob::default();
                let line_num = format!("{:>width$} │ ", idx + 1, width = gutter_digits);
                job.append(
                    &line_num,
                    0.0,
                    TextFormat {
                        font_id: mono_font.clone(),
                        color: palette.text_muted,
                        ..Default::default()
                    },
                );
                if line.segments.is_empty() {
                    job.append(
                        " ",
                        0.0,
                        TextFormat {
                            font_id: mono_font.clone(),
                            color: palette.text_primary,
                            ..Default::default()
                        },
                    );
                } else {
                    for (rgb, text) in &line.segments {
                        let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        job.append(
                            text,
                            0.0,
                            TextFormat {
                                font_id: mono_font.clone(),
                                color,
                                ..Default::default()
                            },
                        );
                    }
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(row_h);
                    ui.add(egui::Label::new(job));
                });
            }
        });
}

fn render_markdown_lines(ui: &mut Ui, lines: &[PreviewStyledLine], snap: &UiContextSnapshot<'_>) {
    let palette = snap.palette;
    let base_size = snap.density.font_size();
    let mono_size = snap.density.mono_font_size();

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut in_code_block = false;
            let mut code_buf = String::new();

            for line in lines {
                let raw: String = line.segments.iter().map(|(_, s)| s.as_str()).collect();
                let trimmed = raw.trim_end_matches(['\r', '\n']);

                if trimmed.trim_start().starts_with("```") {
                    if in_code_block {
                        let code_txt = code_buf.trim_end().to_string();
                        full_width_card(ui, None, palette, |ui| {
                            ui.label(
                                RichText::new(&code_txt)
                                    .monospace()
                                    .size(mono_size)
                                    .color(palette.text_primary),
                            );
                        });
                        code_buf.clear();
                        in_code_block = false;
                    } else {
                        in_code_block = true;
                    }
                    continue;
                }

                if in_code_block {
                    code_buf.push_str(trimmed);
                    code_buf.push('\n');
                    continue;
                }

                if let Some(h1) = trimmed.strip_prefix("# ") {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(h1)
                            .size(base_size + 5.0)
                            .strong()
                            .color(palette.accent),
                    );
                    ui.separator();
                } else if let Some(h2) = trimmed.strip_prefix("## ") {
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(h2)
                            .size(base_size + 3.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                } else if let Some(h3) = trimmed.strip_prefix("### ") {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(h3)
                            .size(base_size + 1.5)
                            .strong()
                            .color(palette.info),
                    );
                } else if trimmed == "---" || trimmed == "***" {
                    ui.separator();
                } else if let Some(quote) = trimmed.strip_prefix("> ") {
                    ui.horizontal(|ui| {
                        let (bar_rect, _) = ui.allocate_exact_size(
                            Vec2::new(3.0, base_size + 4.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(bar_rect, 1.0, palette.accent);
                        ui.label(render_inline_markdown_job(
                            quote,
                            base_size,
                            mono_size,
                            palette.text_secondary,
                            palette,
                        ));
                    });
                } else if let Some(item) = trimmed
                    .strip_prefix("- ")
                    .or_else(|| trimmed.strip_prefix("* "))
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("  •").color(palette.accent));
                        ui.label(render_inline_markdown_job(
                            item,
                            base_size,
                            mono_size,
                            palette.text_primary,
                            palette,
                        ));
                    });
                } else if let Some((num_prefix, rest)) = split_ordered_list_item(trimmed) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("  {num_prefix}"))
                                .strong()
                                .color(palette.accent),
                        );
                        ui.label(render_inline_markdown_job(
                            rest,
                            base_size,
                            mono_size,
                            palette.text_primary,
                            palette,
                        ));
                    });
                } else if trimmed.is_empty() {
                    ui.add_space(4.0);
                } else {
                    ui.label(render_inline_markdown_job(
                        trimmed,
                        base_size,
                        mono_size,
                        palette.text_primary,
                        palette,
                    ));
                }
            }

            if in_code_block && !code_buf.is_empty() {
                let code_txt = code_buf.trim_end().to_string();
                full_width_card(ui, None, palette, |ui| {
                    ui.label(
                        RichText::new(&code_txt)
                            .monospace()
                            .size(mono_size)
                            .color(palette.text_primary),
                    );
                });
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_image_preview(
    ui: &mut Ui,
    path: &Path,
    width: usize,
    height: usize,
    orig_width: usize,
    orig_height: usize,
    rgba: &[u8],
    snap: &UiContextSnapshot<'_>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    let tex_cache_id = Id::new("velofm_preview_tex_cache");
    let cached_hit = ui.ctx().data(|d| {
        d.get_temp::<Option<CachedPreviewTexture>>(tex_cache_id)
            .flatten()
            .filter(|c| c.path == path && c.width == width && c.height == height)
            .map(|c| c.handle)
    });

    let texture = if let Some(handle) = cached_hit {
        handle
    } else {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            let err_txt = match lang {
                Language::En => "Invalid image buffer",
                Language::Tr => "Geçersiz görsel verisi",
            };
            ui.label(RichText::new(err_txt).color(palette.error));
            return;
        }
        let img = ColorImage::from_rgba_unmultiplied([width, height], rgba);
        let handle = ui.ctx().load_texture(
            format!("velofm_preview_{}", path.display()),
            img,
            TextureOptions::LINEAR,
        );
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                tex_cache_id,
                Some(CachedPreviewTexture {
                    path: path.to_path_buf(),
                    width,
                    height,
                    handle: handle.clone(),
                }),
            );
        });
        handle
    };

    let view_state_id = Id::new("velofm_preview_img_zoom");
    let view_path_id = Id::new("velofm_preview_img_path");
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<ImageViewState>(view_state_id))
        .unwrap_or_default();
    let prev_path = ui.ctx().data(|d| d.get_temp::<PathBuf>(view_path_id));
    if prev_path.as_deref() != Some(path) {
        state = ImageViewState::default();
        ui.ctx().data_mut(|d| d.insert_temp(view_path_id, path.to_path_buf()));
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        ui.label(
            RichText::new(format!("{orig_width} × {orig_height} px"))
                .small()
                .color(palette.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if modern_button_small(ui, "+", ButtonVariant::Secondary, true, palette).clicked() {
                state.fit_to_panel = false;
                state.zoom = (state.zoom * 1.25).clamp(0.1, 8.0);
            }
            if modern_button_small(ui, "100%", ButtonVariant::Secondary, true, palette).clicked() {
                state.fit_to_panel = false;
                state.zoom = 1.0;
            }
            if modern_button_small(ui, "-", ButtonVariant::Secondary, true, palette).clicked() {
                state.fit_to_panel = false;
                state.zoom = (state.zoom / 1.25).clamp(0.1, 8.0);
            }
            if modern_button_small(
                ui,
                tr(lang, "preview.img_fit"),
                if state.fit_to_panel {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                true,
                palette,
            )
            .clicked()
            {
                state.fit_to_panel = true;
            }
            if !state.fit_to_panel {
                ui.label(
                    RichText::new(format!("{:.0}%", state.zoom * 100.0))
                        .small()
                        .color(palette.text_muted),
                );
            }
        });
    });

    ui.add_space(4.0);

    let avail = ui.available_size();
    let display_size = if state.fit_to_panel {
        let nat_w = orig_width.max(1) as f32;
        let nat_h = orig_height.max(1) as f32;
        let scale = ((avail.x - 16.0).max(64.0) / nat_w)
            .min((avail.y - 16.0).max(64.0) / nat_h)
            .min(1.0);
        Vec2::new(nat_w * scale, nat_h * scale)
    } else {
        Vec2::new(orig_width.max(1) as f32 * state.zoom, orig_height.max(1) as f32 * state.zoom)
    };

    let frame_resp = egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::both()
                .id_salt(("velofm_preview_img_scroll", path))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        let (img_rect, _) = ui.allocate_exact_size(display_size, Sense::hover());
                        paint_checkerboard(ui.painter_at(img_rect), img_rect, palette);
                        egui::Image::new((texture.id(), display_size)).paint_at(ui, img_rect);
                    });
                });
        });

    if frame_resp.response.hovered() || ui.rect_contains_pointer(frame_resp.response.rect) {
        let ctrl_wheel = ui.input(|i| {
            if i.modifiers.ctrl {
                i.raw_scroll_delta.y
            } else {
                0.0
            }
        });
        if ctrl_wheel.abs() > 0.5 {
            state.fit_to_panel = false;
            let factor = if ctrl_wheel > 0.0 { 1.15 } else { 1.0 / 1.15 };
            state.zoom = (state.zoom * factor).clamp(0.1, 8.0);
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(view_state_id, state));
}

fn paint_checkerboard(painter: egui::Painter, rect: Rect, p: &ThemePalette) {
    let cell = 10.0_f32;
    let light = with_alpha(p.text_muted, 34);
    let dark = p.bg_recessed;
    painter.rect_filled(rect, CornerRadius::ZERO, dark);
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 0 {
                let x = rect.left() + c as f32 * cell;
                let y = rect.top() + r as f32 * cell;
                let sq = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell)).intersect(rect);
                if sq.width() > 0.0 && sq.height() > 0.0 {
                    painter.rect_filled(sq, CornerRadius::ZERO, light);
                }
            }
        }
    }
}

fn split_ordered_list_item(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1] == b' ' {
        Some((&line[..=i], &line[i + 2..]))
    } else {
        None
    }
}

fn render_inline_markdown_job(
    text: &str,
    base_size: f32,
    mono_size: f32,
    base_color: Color32,
    palette: &ThemePalette,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut rest = text;
    let body_font = FontId::proportional(base_size);
    let mono_font = FontId::new(mono_size, FontFamily::Monospace);

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("`") {
            if let Some(end) = after.find('`') {
                job.append(
                    &after[..end],
                    0.0,
                    TextFormat {
                        font_id: mono_font.clone(),
                        color: palette.info,
                        background: with_alpha(palette.bg_secondary, 180),
                        ..Default::default()
                    },
                );
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                job.append(
                    &after[..end],
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(base_size),
                        color: palette.text_primary,
                        underline: Stroke::NONE,
                        ..Default::default()
                    },
                );
                rest = &after[end + 2..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('*') {
            if let Some(end) = after.find('*') {
                if end > 0 {
                    job.append(
                        &after[..end],
                        0.0,
                        TextFormat {
                            font_id: body_font.clone(),
                            color: base_color,
                            italics: true,
                            ..Default::default()
                        },
                    );
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(mid) = after.find("](") {
                if let Some(end) = after[mid + 2..].find(')') {
                    let link_text = &after[..mid];
                    job.append(
                        link_text,
                        0.0,
                        TextFormat {
                            font_id: body_font.clone(),
                            color: palette.accent,
                            underline: Stroke::new(1.0_f32, palette.accent),
                            ..Default::default()
                        },
                    );
                    rest = &after[mid + 2 + end + 1..];
                    continue;
                }
            }
        }

        let next_special = rest[1..]
            .find(['`', '*', '['])
            .map(|i| i + 1)
            .unwrap_or(rest.len());
        job.append(
            &rest[..next_special],
            0.0,
            TextFormat {
                font_id: body_font.clone(),
                color: base_color,
                ..Default::default()
            },
        );
        rest = &rest[next_special..];
    }
    job
}

fn render_hex_preview(
    ui: &mut Ui,
    rows: &[String],
    truncated: bool,
    snap: &UiContextSnapshot<'_>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mono_size = (snap.density.mono_font_size() * snap.config.font_scale).max(11.0);
    let mono_font = FontId::new(mono_size, FontFamily::Monospace);

    ui.horizontal_wrapped(|ui| {
        badge_pill(
            ui,
            tr(lang, "preview.binary"),
            palette.warning,
            contrast_fg(palette.warning),
        );
        ui.label(
            RichText::new(format!("{} {}", rows.len(), tr(lang, "preview.lines")))
                .small()
                .color(palette.text_secondary),
        );
        if truncated {
            let trunc_lbl = match lang {
                Language::En => "Truncated",
                Language::Tr => "Kırpıldı",
            };
            badge_pill(
                ui,
                trunc_lbl,
                palette.warning,
                contrast_fg(palette.warning),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if modern_button_small(
                ui,
                tr(lang, "preview.copy_code"),
                ButtonVariant::Secondary,
                !rows.is_empty(),
                palette,
            )
            .clicked()
            {
                ui.ctx().copy_text(rows.join("\n"));
            }
        });
    });
    ui.add_space(4.0);

    egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::both()
                .id_salt("velofm_preview_hex_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.label(
                        RichText::new("Offset   | 00 01 02 03 04 05 06 07  08 09 0A 0B 0C 0D 0E 0F | ASCII")
                            .font(mono_font.clone())
                            .color(palette.text_muted),
                    );
                    ui.separator();
                    for row in rows {
                        let mut job = LayoutJob::default();
                        if let Some((offset, rest)) = row.split_once(" | ") {
                            job.append(
                                offset,
                                0.0,
                                TextFormat {
                                    font_id: mono_font.clone(),
                                    color: palette.accent,
                                    ..Default::default()
                                },
                            );
                            job.append(
                                " | ",
                                0.0,
                                TextFormat {
                                    font_id: mono_font.clone(),
                                    color: palette.text_muted,
                                    ..Default::default()
                                },
                            );
                            if let Some((hex_part, ascii_part)) = rest.rsplit_once(" | ") {
                                job.append(
                                    hex_part,
                                    0.0,
                                    TextFormat {
                                        font_id: mono_font.clone(),
                                        color: palette.text_primary,
                                        ..Default::default()
                                    },
                                );
                                job.append(
                                    " | ",
                                    0.0,
                                    TextFormat {
                                        font_id: mono_font.clone(),
                                        color: palette.text_muted,
                                        ..Default::default()
                                    },
                                );
                                job.append(
                                    ascii_part,
                                    0.0,
                                    TextFormat {
                                        font_id: mono_font.clone(),
                                        color: palette.text_secondary,
                                        ..Default::default()
                                    },
                                );
                            } else {
                                job.append(
                                    rest,
                                    0.0,
                                    TextFormat {
                                        font_id: mono_font.clone(),
                                        color: palette.text_primary,
                                        ..Default::default()
                                    },
                                );
                            }
                        } else {
                            job.append(
                                row,
                                0.0,
                                TextFormat {
                                    font_id: mono_font.clone(),
                                    color: palette.text_primary,
                                    ..Default::default()
                                },
                            );
                        }
                        ui.label(job);
                    }
                });
        });
}

fn render_archive_preview(
    ui: &mut Ui,
    path: &Path,
    entries: &[ArchiveEntry],
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let total_uncompressed: u64 = entries.iter().map(|e| e.uncompressed_size).sum();

    ui.horizontal_wrapped(|ui| {
        badge_pill(
            ui,
            tr(lang, "preview.archive"),
            palette.info,
            contrast_fg(palette.info),
        );
        ui.label(
            RichText::new(format!(
                "{} {} • {}",
                entries.len(),
                tr(lang, "archive.entries"),
                format_bytes(total_uncompressed)
            ))
            .small()
            .color(palette.text_secondary),
        );
        if modern_button_small(
            ui,
            tr(lang, "preview.extract_here"),
            ButtonVariant::Primary,
            true,
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::ExtractArchiveHere(path.to_path_buf()));
        }
        if modern_button_small(
            ui,
            tr(lang, "tool.archive"),
            ButtonVariant::Secondary,
            true,
            palette,
        )
        .on_hover_text(tr(lang, "archive.extract_all"))
        .clicked()
        {
            actions.push(UiAction::OpenArchive(path.to_path_buf()));
        }
    });
    ui.add_space(4.0);

    egui::Frame::new()
        .fill(palette.bg_primary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("velofm_preview_archive_grid")
                        .num_columns(3)
                        .striped(true)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new(tr(lang, "col.name")).strong().small());
                            ui.label(RichText::new(tr(lang, "col.size")).strong().small());
                            let ratio_lbl = match lang {
                                Language::En => "Ratio",
                                Language::Tr => "Oran",
                            };
                            ui.label(RichText::new(ratio_lbl).strong().small());
                            ui.end_row();

                            for entry in entries.iter().take(500) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if entry.is_dir {
                                        let (icon_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(13.0),
                                            egui::Sense::hover(),
                                        );
                                        paint_folder_icon(
                                            ui.painter(),
                                            icon_r,
                                            palette.accent,
                                            palette.border,
                                        );
                                    }
                                    ui.label(
                                        RichText::new(&entry.name).small().color(if entry.is_dir {
                                            palette.accent
                                        } else {
                                            palette.text_primary
                                        }),
                                    );
                                });
                                ui.label(
                                    RichText::new(if entry.is_dir {
                                        "--".to_string()
                                    } else {
                                        format_bytes(entry.uncompressed_size)
                                    })
                                    .small()
                                    .color(palette.text_secondary),
                                );
                                let ratio = if entry.uncompressed_size > 0 {
                                    let saved = 100.0
                                        - (entry.compressed_size as f64
                                            / entry.uncompressed_size as f64
                                            * 100.0);
                                    format!("{saved:.0}%")
                                } else {
                                    "--".to_string()
                                };
                                ui.label(
                                    RichText::new(ratio).small().color(palette.text_muted),
                                );
                                ui.end_row();
                            }
                        });
                });
        });
}

fn render_dir_summary(
    ui: &mut Ui,
    item_count: usize,
    dir_count: usize,
    file_count: usize,
    total_bytes: u64,
    snap: &UiContextSnapshot<'_>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    full_width_card(ui, Some(tr(lang, "preview.dir")), palette, |ui| {
            egui::Grid::new("velofm_dir_summary_grid")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "preview.items")).color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new(item_count.to_string())
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new(tr(lang, "kind.folder")).color(palette.text_secondary),
                    );
                    ui.label(RichText::new(dir_count.to_string()).color(palette.info));
                    ui.end_row();

                    ui.label(RichText::new(tr(lang, "kind.file")).color(palette.text_secondary));
                    ui.label(RichText::new(file_count.to_string()).color(palette.text_primary));
                    ui.end_row();

                    ui.label(RichText::new(tr(lang, "props.size")).color(palette.text_secondary));
                    ui.label(
                        RichText::new(format_bytes(total_bytes))
                            .strong()
                            .color(palette.success),
                    );
                    ui.end_row();
                });
    });
}

fn badge_pill(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(fg));
        });
}
