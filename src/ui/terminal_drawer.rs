use crate::model::{tr, TerminalApp};
use crate::ui::icons::{
    icon_button, paint_maximize_icon, paint_nav_icon, paint_terminal_icon, NavIconKind,
};
use crate::ui::theme::ThemePalette;
use crate::ui::widgets::{modern_button_small, ButtonVariant};
use crate::ui::{shared_state, TerminalDrawerState, ToastItem, ToastKind, UiAction, UiContextSnapshot};
use egui::{
    text::LayoutJob, Align, Color32, CornerRadius, FontId, Id, Key, Layout, Rect, RichText,
    ScrollArea, Sense, Stroke, TextFormat, UiBuilder, Vec2,
};
use std::path::Path;
use std::time::Instant;

/// Parses basic ANSI SGR escapes (`\x1b[...m`) into colored spans so console output renders cleanly.
fn build_ansi_log_job(
    text: &str,
    font_id: FontId,
    default_color: Color32,
    p: &ThemePalette,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut cur_color = default_color;
    let mut rest = text;
    while let Some(esc_idx) = rest.find('\x1b') {
        if esc_idx > 0 {
            job.append(
                &rest[..esc_idx],
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: cur_color,
                    ..Default::default()
                },
            );
        }
        let after = &rest[esc_idx + 1..];
        if let Some(csi) = after.strip_prefix('[') {
            if let Some(end_idx) = csi.find(|c: char| ('@'..='~').contains(&c)) {
                let params = &csi[..end_idx];
                let cmd = csi.as_bytes()[end_idx] as char;
                if cmd == 'm' {
                    for code in params.split(';') {
                        match code {
                            "" | "0" | "39" => cur_color = default_color,
                            "31" | "91" => cur_color = p.error,
                            "32" | "92" => cur_color = p.success,
                            "33" | "93" => cur_color = p.warning,
                            "34" | "94" | "36" | "96" => cur_color = p.info,
                            "35" | "95" => cur_color = p.accent,
                            "90" => cur_color = p.text_muted,
                            "37" | "97" => cur_color = p.text_primary,
                            _ => {}
                        }
                    }
                }
                rest = &csi[end_idx + 1..];
                continue;
            }
        }
        rest = after;
    }
    if !rest.is_empty() {
        job.append(
            rest,
            0.0,
            TextFormat {
                font_id,
                color: cur_color,
                ..Default::default()
            },
        );
    }
    job
}

/// Returns black or white foreground text ensuring >= 4.5:1 contrast against `bg`.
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

/// Truncates a long path string from the left so trailing directory segments remain readable.
fn elide_left(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 4 {
        return text.to_string();
    }
    let skip = count - (max_chars - 1);
    let tail: String = text.chars().skip(skip).collect();
    format!("…{tail}")
}

/// Shortens a folder name from the right when used inside the compact prompt badge.
fn elide_right(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 4 {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars - 1).collect();
    format!("{head}…")
}

/// Formats the configured external terminal hint label from `AppConfig`.
fn external_terminal_hint(snap: &UiContextSnapshot<'_>) -> String {
    let base = tr(snap.lang, snap.config.external_terminal.i18n_key());
    if snap.config.external_terminal == TerminalApp::Custom {
        let custom = snap.config.custom_terminal_command.trim();
        if !custom.is_empty() {
            return format!("{base} ({custom})");
        }
    }
    base.to_string()
}

/// Renders the collapsible Quick PowerShell bottom drawer in a non-overlapping 3-band layout:
/// 1) Single-line header bar (fixed 28 px, right controls never pushed off-screen)
/// 2) Scrollable console log viewport (stretches to fill middle space)
/// 3) Pinned command input bar (fixed 38 px, never overflows or clips)
pub fn render_terminal_drawer(
    ui: &mut egui::Ui,
    cwd: &Path,
    state: &mut TerminalDrawerState,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let palette = snap.palette;
    let lang = snap.lang;
    let mono_size = (snap.density.mono_font_size() * snap.config.font_scale).max(12.0);

    // Sync state.height with configured terminal_default_height when config changes or on first show.
    let cfg_height_id = Id::new("velofm_terminal_cfg_height");
    let target_cfg_h = snap.config.terminal_default_height.clamp(120.0, 720.0);
    let last_cfg_h = ui.ctx().data(|d| d.get_temp::<f32>(cfg_height_id));
    if last_cfg_h != Some(target_cfg_h) {
        state.height = target_cfg_h;
        ui.ctx().data_mut(|d| d.insert_temp(cfg_height_id, target_cfg_h));
    }

    let console_bg = palette.bg_primary;
    let chip_bg = palette.bg_elevated;

    let cursor_id = Id::new("velofm_terminal_history_cursor");
    let draft_id = Id::new("velofm_terminal_history_draft");
    let mut hist_cursor = ui.ctx().data(|d| d.get_temp::<Option<usize>>(cursor_id)).flatten();
    let mut hist_draft = ui
        .ctx()
        .data(|d| d.get_temp::<String>(draft_id))
        .unwrap_or_default();

    let full_rect = ui.available_rect_before_wrap();
    const HEADER_H: f32 = 28.0;
    const GAP: f32 = 6.0;
    const INPUT_H: f32 = 38.0;

    let header_rect = Rect::from_min_max(
        full_rect.min,
        egui::pos2(full_rect.max.x, (full_rect.min.y + HEADER_H).min(full_rect.max.y)),
    );
    let input_top = (full_rect.max.y - INPUT_H).max(header_rect.max.y + GAP);
    let input_rect = Rect::from_min_max(
        egui::pos2(full_rect.min.x, input_top),
        egui::pos2(full_rect.max.x, full_rect.max.y.max(input_top)),
    );
    let log_top = (header_rect.max.y + GAP).min(input_rect.min.y);
    let log_bottom = (input_rect.min.y - GAP).max(log_top);
    let log_rect = Rect::from_min_max(
        egui::pos2(full_rect.min.x, log_top),
        egui::pos2(full_rect.max.x, log_bottom),
    );

    // Reserve full band bounds upfront so child UIs never alter outer panel sizing.
    ui.advance_cursor_after_rect(full_rect);

    let ext_term_hint = external_terminal_hint(snap);

    // =========================================================================
    // Band 1: Single-line Header Bar
    // =========================================================================
    ui.allocate_new_ui(
        UiBuilder::new()
            .max_rect(header_rect)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.set_clip_rect(header_rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = 6.0;

            if icon_button(
                ui,
                Vec2::splat(22.0),
                true,
                false,
                palette,
                |painter, r, col| paint_nav_icon(painter, r, NavIconKind::Close, col),
            )
            .on_hover_text(format!("{} (Ctrl+` / Esc)", tr(lang, "modal.close")))
            .clicked()
            {
                actions.push(UiAction::ToggleTerminal);
            }

            let expand_tip = if state.expanded {
                tr(lang, "terminal.restore")
            } else {
                tr(lang, "terminal.expand")
            };
            if icon_button(
                ui,
                Vec2::splat(22.0),
                true,
                state.expanded,
                palette,
                |painter, r, col| {
                    if state.expanded {
                        paint_nav_icon(painter, r, NavIconKind::ChevronDown, col);
                    } else {
                        paint_maximize_icon(painter, r, col);
                    }
                },
            )
            .on_hover_text(expand_tip)
            .clicked()
            {
                state.expanded = !state.expanded;
                if !state.expanded {
                    state.height = target_cfg_h;
                }
            }

            if modern_button_small(
                ui,
                tr(lang, "terminal.clear"),
                ButtonVariant::Secondary,
                !state.log.is_empty(),
                palette,
            )
            .on_hover_text("Ctrl+L")
            .clicked()
            {
                state.log.clear();
                actions.push(UiAction::ClearTerminal);
            }

            if modern_button_small(
                ui,
                tr(lang, "terminal.copy"),
                ButtonVariant::Secondary,
                !state.log.is_empty(),
                palette,
            )
            .on_hover_text(tr(lang, "terminal.copy"))
            .clicked()
            {
                let combined = state
                    .log
                    .iter()
                    .map(|(cmd, out, _)| {
                        if out.trim().is_empty() {
                            format!("PS> {cmd}")
                        } else {
                            format!("PS> {cmd}\n{}", out.trim_end())
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                ui.ctx().copy_text(combined);
                if let Ok(mut s) = shared_state(ui.ctx()).lock() {
                    s.toasts.push(ToastItem {
                        message: tr(lang, "toast.copied_output").to_string(),
                        kind: ToastKind::Success,
                        created_at: Instant::now(),
                    });
                }
            }

            let narrow_header = header_rect.width() < 650.0;
            let ext_lbl = if narrow_header {
                "Ext".to_string()
            } else {
                tr(lang, "terminal.external").to_string()
            };
            if modern_button_small(ui, &ext_lbl, ButtonVariant::Secondary, true, palette)
                .on_hover_text(format!(
                    "{}: {ext_term_hint}",
                    tr(lang, "settings.external_terminal")
                ))
                .clicked()
            {
                actions.push(UiAction::OpenExternalTerminal(cwd.to_path_buf()));
            }

            if state.running {
                ui.label(
                    RichText::new(tr(lang, "terminal.running"))
                        .small()
                        .color(palette.accent),
                );
                ui.spinner();
            }

            // Remaining left portion of header bar
            let left_header_rect = ui.available_rect_before_wrap();
            if left_header_rect.width() > 40.0 {
                ui.allocate_new_ui(
                    UiBuilder::new()
                        .max_rect(left_header_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.set_clip_rect(left_header_rect.intersect(ui.clip_rect()));
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let (tir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        paint_terminal_icon(ui.painter(), tir, palette.accent);

                        if left_header_rect.width() > 220.0 {
                            ui.label(
                                RichText::new(tr(lang, "terminal.title"))
                                    .strong()
                                    .color(palette.accent),
                            );
                        }

                        let full_cwd = cwd.display().to_string();
                        let max_chars = ((left_header_rect.width() - 120.0) / 7.5).clamp(14.0, 42.0) as usize;
                        let short_cwd = elide_left(&full_cwd, max_chars);
                        if modern_button_small(
                            ui,
                            &short_cwd,
                            ButtonVariant::Ghost,
                            true,
                            palette,
                        )
                        .on_hover_text(format!("{full_cwd}\n{}", tr(lang, "action.copy_path")))
                        .clicked()
                        {
                            ui.ctx().copy_text(full_cwd);
                        }

                        if ui.available_width() > 130.0 && !narrow_header {
                            ui.separator();
                            for preset in ["git status", "ls", "pwd"] {
                                if ui.available_width() < 70.0 {
                                    break;
                                }
                                if modern_button_small(
                                    ui,
                                    preset,
                                    ButtonVariant::Secondary,
                                    !state.running,
                                    palette,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::RunTerminalCommand(preset.to_string()));
                                    hist_cursor = None;
                                }
                            }
                        }
                    },
                );
            }
        },
    );

    // =========================================================================
    // Band 2: Console Output Viewport
    // =========================================================================
    if log_rect.height() > 8.0 {
        ui.painter().rect(
            log_rect,
            CornerRadius::same(6),
            console_bg,
            Stroke::new(1.0_f32, palette.border),
            egui::StrokeKind::Inside,
        );
        let log_inner = log_rect.shrink2(egui::vec2(10.0, 8.0));
        if log_inner.height() > 4.0 && log_inner.width() > 4.0 {
            ui.allocate_new_ui(
                UiBuilder::new()
                    .max_rect(log_inner)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.set_clip_rect(log_inner.intersect(ui.clip_rect()));
                    ScrollArea::both()
                        .id_salt("velofm_terminal_log_scroll")
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if state.log.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(tr(lang, "terminal.placeholder"))
                                        .monospace()
                                        .size(mono_size)
                                        .color(palette.text_secondary),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {}",
                                        tr(lang, "props.location"),
                                        cwd.display()
                                    ))
                                    .small()
                                    .monospace()
                                    .color(palette.text_muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {ext_term_hint}  •  ↑/↓  •  Ctrl+L: {}  •  Esc: {}",
                                        tr(lang, "settings.external_terminal"),
                                        tr(lang, "terminal.clear"),
                                        tr(lang, "modal.close"),
                                    ))
                                    .small()
                                    .monospace()
                                    .color(palette.text_muted),
                                );
                            } else {
                                for (cmd, output, is_err) in &state.log {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (badge, badge_col) = if *is_err {
                                            ("✗", palette.error)
                                        } else {
                                            ("✓", palette.success)
                                        };
                                        ui.label(
                                            RichText::new(badge)
                                                .monospace()
                                                .size(mono_size)
                                                .strong()
                                                .color(badge_col),
                                        );
                                        ui.label(
                                            RichText::new("PS>")
                                                .monospace()
                                                .size(mono_size)
                                                .strong()
                                                .color(palette.accent),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(cmd)
                                                    .monospace()
                                                    .size(mono_size)
                                                    .strong()
                                                    .color(palette.text_primary),
                                            )
                                            .selectable(true),
                                        );
                                    });

                                    let trimmed_out = output.trim_end();
                                    if !trimmed_out.is_empty() {
                                        let job = build_ansi_log_job(
                                            trimmed_out,
                                            FontId::monospace(mono_size),
                                            if *is_err {
                                                palette.error
                                            } else {
                                                palette.text_secondary
                                            },
                                            palette,
                                        );
                                        ui.add(egui::Label::new(job).selectable(true));
                                    }
                                    ui.add_space(6.0);
                                }
                            }

                            if state.running {
                                ui.label(
                                    RichText::new(format!("⏳ {}", tr(lang, "terminal.running")))
                                        .small()
                                        .monospace()
                                        .color(palette.accent),
                                );
                            }
                        });
                },
            );
        }
    }

    // =========================================================================
    // Band 3: Pinned Command Input Bar (Exact Split — Never Overflows)
    // =========================================================================
    let input_id = Id::new("velofm_terminal_input");
    let has_input_focus = ui.ctx().memory(|m| m.has_focus(input_id));
    let bar_stroke = if has_input_focus {
        Stroke::new(1.5_f32, palette.accent)
    } else {
        Stroke::new(1.0_f32, palette.border)
    };
    ui.painter().rect(
        input_rect,
        CornerRadius::same(6),
        console_bg,
        bar_stroke,
        egui::StrokeKind::Inside,
    );

    let bar_inner = input_rect.shrink2(egui::vec2(8.0, 5.0));
    let run_label = tr(lang, "terminal.run");
    let desired_btn_w = (run_label.chars().count() as f32 * 8.0 + 36.0).max(88.0);
    let btn_w = desired_btn_w.min((bar_inner.width() * 0.36).max(88.0));
    let btn_rect = Rect::from_min_max(
        egui::pos2((bar_inner.max.x - btn_w).max(bar_inner.min.x), bar_inner.min.y),
        bar_inner.max,
    );
    let left_input_rect = Rect::from_min_max(
        bar_inner.min,
        egui::pos2((btn_rect.min.x - 8.0).max(bar_inner.min.x + 40.0), bar_inner.max.y),
    );

    let mut enter_submit = false;
    ui.allocate_new_ui(
        UiBuilder::new()
            .max_rect(left_input_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(left_input_rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = 8.0;

            let folder_label = cwd
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map(|s| elide_right(s, 18))
                .unwrap_or_else(|| elide_right(&cwd.display().to_string(), 18));

            ui.label(
                RichText::new(format!("PS {folder_label}>"))
                    .monospace()
                    .size(mono_size)
                    .strong()
                    .color(palette.accent),
            )
            .on_hover_text(cwd.display().to_string());

            let edit_w = ui.available_width().max(60.0);
            let mut te_out = egui::TextEdit::singleline(&mut state.input)
                .id(input_id)
                .frame(false)
                .font(FontId::monospace(mono_size))
                .desired_width(edit_w)
                .hint_text(tr(lang, "terminal.placeholder"))
                .show(ui);
            let resp = te_out.response.clone();

            if state.focus_input {
                resp.request_focus();
                state.focus_input = false;
            }

            if resp.has_focus() {
                let (ctrl_l, up, down) = ui.input(|i| {
                    (
                        i.modifiers.ctrl && i.key_pressed(Key::L),
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                    )
                });
                if ctrl_l {
                    state.log.clear();
                    actions.push(UiAction::ClearTerminal);
                } else if !state.history.is_empty() && (up || down) {
                    let mut changed = false;
                    if up {
                        if hist_cursor.is_none() {
                            hist_draft = state.input.clone();
                        }
                        let next = match hist_cursor {
                            None => state.history.len() - 1,
                            Some(0) => 0,
                            Some(i) => i - 1,
                        };
                        hist_cursor = Some(next);
                        state.input = state.history[next].clone();
                        changed = true;
                    } else if down {
                        match hist_cursor {
                            Some(i) if i + 1 < state.history.len() => {
                                let next = i + 1;
                                hist_cursor = Some(next);
                                state.input = state.history[next].clone();
                                changed = true;
                            }
                            Some(_) => {
                                hist_cursor = None;
                                state.input = std::mem::take(&mut hist_draft);
                                changed = true;
                            }
                            None => {}
                        }
                    }
                    if changed {
                        let len = state.input.chars().count();
                        te_out.state.cursor.set_char_range(Some(
                            egui::text::CCursorRange::one(egui::text::CCursor::new(len)),
                        ));
                        te_out.state.store(ui.ctx(), input_id);
                    }
                }
            }

            enter_submit = (resp.has_focus() || resp.lost_focus())
                && ui.input(|i| i.key_pressed(Key::Enter));
        },
    );

    let mut run_clicked = false;
    let run_fg = if state.running {
        palette.text_muted
    } else {
        contrast_fg(palette.accent)
    };
    ui.allocate_new_ui(
        UiBuilder::new()
            .max_rect(btn_rect)
            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        |ui| {
            ui.set_clip_rect(btn_rect.intersect(ui.clip_rect()));
            let run_btn = egui::Button::new(
                RichText::new(format!("▶ {}", tr(lang, "terminal.run")))
                    .small()
                    .strong()
                    .color(run_fg),
            )
            .fill(if state.running {
                chip_bg
            } else {
                palette.accent
            })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(5))
            .min_size(btn_rect.size());
            run_clicked = ui.add_enabled(!state.running, run_btn).clicked();
        },
    );

    if (enter_submit || run_clicked) && !state.running {
        let cmd = state.input.trim().to_string();
        if !cmd.is_empty() {
            actions.push(UiAction::RunTerminalCommand(cmd));
            state.input.clear();
            hist_draft.clear();
            hist_cursor = None;
            state.focus_input = true;
            ui.ctx().memory_mut(|m| m.request_focus(input_id));
        } else if enter_submit {
            state.focus_input = true;
            ui.ctx().memory_mut(|m| m.request_focus(input_id));
        }
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(cursor_id, hist_cursor);
        d.insert_temp(draft_id, hist_draft);
    });
    actions
}
