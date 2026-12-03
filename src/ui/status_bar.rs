use crate::model::{
    format_bytes, tr, tr_fmt, ActiveTool, DriveInfo, TransferState, UpdateState, ViewMode,
};
use crate::ui::icons::{
    paint_copy_icon, paint_cut_icon, paint_diff_icon, paint_nav_icon, paint_pin_icon,
    paint_search_icon, paint_terminal_icon, paint_transfer_icon, paint_update_icon, NavIconKind,
};
use crate::ui::theme::{with_alpha, ThemePalette};
use crate::ui::{shared_state, PaneState, UiAction, UiContextSnapshot};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Stroke, Vec2,
};

/// Renders the bottom status bar (item counts, selection summary, free space, Commander quick actions, and right-side status pills).
pub fn render_status_bar(
    ui: &mut egui::Ui,
    active_pane: &PaneState,
    drives: &[DriveInfo],
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = snap.palette;
    let lang = snap.lang;
    let tab = active_pane.current_tab();

    let (
        scan_ms,
        show_transfer_popup,
        shelf_count,
        shelf_open,
        terminal_open,
        clip_count,
        clip_is_cut,
        update_state,
    ) = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        let ms = g.scan_latency_ms.get(active_pane.id).copied().flatten();
        (
            ms,
            g.show_transfer_popup,
            g.shelf_items.len(),
            g.shelf_open,
            g.terminal_open,
            g.clipboard_count,
            g.clipboard_is_cut,
            g.update_state.clone(),
        )
    };

    let avail_w = ui.available_width();
    let compact_pills = avail_w < 960.0;
    let show_commander_labels = avail_w >= 1180.0;
    let show_commander_bar = snap.dual_pane && avail_w >= 860.0;
    let show_free_space = avail_w >= 620.0;
    let show_filter_chip = !tab.filter_text.is_empty() && avail_w >= 540.0;
    let show_grid_zoom = tab.view_mode == ViewMode::Grid && avail_w >= 700.0;

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = if compact_pills { 5.0 } else { 8.0 };

        // 1. O(1) Cached Item count
        let total = tab.entries.len();
        let shown = tab.filtered_indices.len();
        let dir_count = tab.dir_count;
        let file_count = tab.file_count;
        let item_summary = if compact_pills {
            if shown == total {
                format!("{total} {}", tr(lang, "status.items"))
            } else {
                format!("{shown}/{total} {}", tr(lang, "status.items"))
            }
        } else if shown == total {
            format!(
                "{total} {} ({dir_count} {}, {file_count} {})",
                tr(lang, "status.items"),
                tr(lang, "kind.folder").to_ascii_lowercase(),
                tr(lang, "kind.file").to_ascii_lowercase(),
            )
        } else {
            format!("{shown} / {total} {}", tr(lang, "status.items"))
        };
        let item_lbl = ui.label(RichText::new(item_summary).small().color(p.text_secondary));
        if let Some(ms) = scan_ms {
            item_lbl.on_hover_text(format!("{ms:.1} ms"));
        }

        ui.separator();

        // 2. O(1) Cached Selected count & bytes
        let sel_count = tab.selected.len();
        if sel_count > 0 {
            let sel_bytes = tab.selected_bytes;
            let sel_text = if sel_bytes > 0 {
                format!(
                    "{sel_count} {} ({})",
                    tr(lang, "status.selected"),
                    format_bytes(sel_bytes)
                )
            } else {
                format!("{sel_count} {}", tr(lang, "status.selected"))
            };
            ui.label(RichText::new(sel_text).small().strong().color(p.text_primary));
        } else {
            ui.label(
                RichText::new(format!("0 {}", tr(lang, "status.selected")))
                    .small()
                    .color(p.text_muted),
            );
        }

        // Clipboard indicator pill
        if clip_count > 0 {
            ui.separator();
            let (clip_txt, clip_col) = if clip_is_cut {
                (format!("{clip_count} {}", tr(lang, "status.cut")), p.warning)
            } else {
                (format!("{clip_count} {}", tr(lang, "status.copied")), p.info)
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                if clip_is_cut {
                    paint_cut_icon(ui.painter(), ir, clip_col);
                } else {
                    paint_copy_icon(ui.painter(), ir, clip_col);
                }
                ui.label(RichText::new(clip_txt).small().color(clip_col));
            });
        }

        // 2b. Clickable Active Filter Chip
        if show_filter_chip {
            ui.separator();
            let chip_resp = Frame::new()
                .fill(with_alpha(p.accent, 28))
                .stroke(Stroke::new(1.0_f32, with_alpha(p.accent, 110)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        paint_search_icon(ui.painter(), sr, p.accent);
                        let mut f_lbl = tab.filter_text.clone();
                        if f_lbl.chars().count() > 14 {
                            f_lbl = format!("{}…", f_lbl.chars().take(13).collect::<String>());
                        }
                        ui.label(RichText::new(format!("{f_lbl} ×")).small().color(p.accent));
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tr(lang, "action.clear_filter"));
            if chip_resp.clicked() {
                actions.push(UiAction::SetFilter {
                    pane_id: active_pane.id,
                    text: String::new(),
                });
            }
        }

        // 3. Active drive free space
        if show_free_space {
            let cur_str = tab.path.to_string_lossy().to_ascii_lowercase();
            if let Some(drive) = drives.iter().find(|d| {
                let dp = d.path.to_string_lossy().to_ascii_lowercase();
                cur_str.starts_with(&dp)
            }) {
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "{} ({}): {}",
                        tr(lang, "status.free"),
                        drive.letter,
                        format_bytes(drive.free_bytes)
                    ))
                    .small()
                    .color(p.text_secondary),
                );
            }
        }

        // 4. Dual-Pane Commander quick buttons (collapse gracefully on narrow viewports)
        if show_commander_bar {
            ui.separator();
            let copy_lbl = if show_commander_labels {
                format!("F5 {}", tr(lang, "action.copy_to_other"))
            } else {
                "F5".to_string()
            };
            if status_pill_button(
                ui,
                Some(&copy_lbl),
                false,
                p.text_secondary,
                p,
                paint_copy_icon,
            )
            .on_hover_text(format!("{} (F5)", tr(lang, "action.copy_to_other")))
            .clicked()
            {
                actions.push(UiAction::CopyToOtherPane);
            }
            let move_lbl = if show_commander_labels {
                format!("Shift+F6 {}", tr(lang, "action.move_to_other"))
            } else {
                "Shift+F6".to_string()
            };
            if status_pill_button(
                ui,
                Some(&move_lbl),
                false,
                p.text_secondary,
                p,
                |painter, rect, col| paint_nav_icon(painter, rect, NavIconKind::Forward, col),
            )
            .on_hover_text(format!("{} (Shift+F6)", tr(lang, "action.move_to_other")))
            .clicked()
            {
                actions.push(UiAction::MoveToOtherPane);
            }
            let diff_text = if show_commander_labels {
                Some(tr(lang, "tool.dir_diff"))
            } else {
                None
            };
            if status_pill_button(ui, diff_text, false, p.text_secondary, p, paint_diff_icon)
                .on_hover_text(format!("{} (Ctrl+D)", tr(lang, "tool.dir_diff")))
                .clicked()
            {
                actions.push(UiAction::OpenTool(ActiveTool::DirDiff));
            }
        }

        // 5. Right-aligned pills: Terminal toggle, Shelf toggle, Transfer progress pill, optional Scan latency
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Terminal toggle pill
            let term_text = if compact_pills {
                None
            } else {
                Some(tr(lang, "terminal.title"))
            };
            if status_pill_button(
                ui,
                term_text,
                terminal_open,
                if terminal_open {
                    p.accent
                } else {
                    p.text_secondary
                },
                p,
                paint_terminal_icon,
            )
            .on_hover_text(format!("{} (Ctrl+`)", tr(lang, "terminal.title")))
            .clicked()
            {
                actions.push(UiAction::ToggleTerminal);
            }

            // Staging File Shelf pill
            let shelf_text_owned;
            let shelf_text = if compact_pills {
                if shelf_count > 0 {
                    shelf_text_owned = format!("{shelf_count}");
                    Some(shelf_text_owned.as_str())
                } else {
                    None
                }
            } else if shelf_count > 0 {
                shelf_text_owned = format!("{} ({shelf_count})", tr(lang, "tool.shelf"));
                Some(shelf_text_owned.as_str())
            } else {
                Some(tr(lang, "tool.shelf"))
            };
            let shelf_active = shelf_open || shelf_count > 0;
            if status_pill_button(
                ui,
                shelf_text,
                shelf_open,
                if shelf_active {
                    p.accent
                } else {
                    p.text_secondary
                },
                p,
                paint_pin_icon,
            )
            .on_hover_text(format!("{} (Ctrl+B / Ctrl+Shift+B)", tr(lang, "tool.shelf")))
            .clicked()
            {
                actions.push(UiAction::ShelfToggle);
            }

            // Single Transfer Queue pill (toggles `velofm_transfer_queue_window` in `modals.rs`)
            let active_job = snap.transfers.iter().find(|j| {
                matches!(
                    j.state,
                    TransferState::Running
                        | TransferState::Paused
                        | TransferState::WaitingConflict
                        | TransferState::Queued
                )
            });
            let (pill_text, pill_icon_col, tooltip) = if let Some(job) = active_job {
                let pct = if job.bytes_total > 0 {
                    ((job.bytes_done as f64 / job.bytes_total as f64) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let mb_s = job.bytes_per_sec / (1024.0 * 1024.0);
                let eta = job
                    .eta_seconds
                    .map(|s| format!(" • {s}s"))
                    .unwrap_or_default();
                let full = format!("{}: {pct:.0}% ({mb_s:.1} MB/s{eta})", tr(lang, "transfer.queue"));
                let text = if compact_pills {
                    format!("{pct:.0}%")
                } else {
                    full.clone()
                };
                (Some(text), p.accent, full)
            } else if !snap.transfers.is_empty() {
                let has_failures = snap
                    .transfers
                    .iter()
                    .any(|j| j.state == TransferState::Failed);
                let col = if has_failures { p.error } else { p.success };
                let full = format!("{}: {}", tr(lang, "transfer.queue"), snap.transfers.len());
                let text = if compact_pills {
                    format!("{}", snap.transfers.len())
                } else {
                    full.clone()
                };
                (Some(text), col, full)
            } else {
                // Collapsed compact icon-only pill when transfers are idle
                let full = format!("{}: {}", tr(lang, "transfer.queue"), tr(lang, "transfer.idle"));
                (None, p.text_muted, full)
            };

            let tr_resp = status_pill_button(
                ui,
                pill_text.as_deref(),
                show_transfer_popup || active_job.is_some(),
                pill_icon_col,
                p,
                paint_transfer_icon,
            )
            .on_hover_text(tooltip);
            if tr_resp.clicked() {
                let shared = shared_state(ui.ctx());
                let mut g = shared.lock().unwrap();
                g.show_transfer_popup = !g.show_transfer_popup;
            }

            // Optional Scan latency badge (gated on `snap.config.show_status_latency`)
            if snap.config.show_status_latency {
                if let Some(ms) = scan_ms {
                    Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{ms:.1} ms"))
                                    .small()
                                    .monospace()
                                    .color(p.success),
                            );
                        });
                }
            }

            // Always-visible Version & Auto-Updater pill on right edge
            let cur_ver = env!("CARGO_PKG_VERSION");
            let (pill_lbl, pill_active, pill_col, tooltip, check_on_click) = match &update_state {
                UpdateState::Idle | UpdateState::UpToDate { .. } => {
                    let tip = tr_fmt(lang, "update.pill_check_tooltip", &[("version", cur_ver)]);
                    (format!("v{cur_ver}"), false, p.text_secondary, tip, true)
                }
                UpdateState::Checking => (
                    if compact_pills {
                        "...".to_string()
                    } else {
                        tr(lang, "update.checking").to_string()
                    },
                    true,
                    p.accent,
                    tr(lang, "update.checking").to_string(),
                    false,
                ),
                UpdateState::Available(rel) => {
                    let text = if compact_pills {
                        format!("v{}", rel.version)
                    } else {
                        tr_fmt(lang, "update.pill_available", &[("version", &rel.version)])
                    };
                    (
                        text,
                        true,
                        p.accent,
                        tr_fmt(lang, "update.available_badge", &[("version", &rel.version)]),
                        false,
                    )
                }
                UpdateState::Downloading {
                    downloaded_bytes,
                    total_bytes,
                    ..
                } => {
                    let pct = total_bytes
                        .filter(|&t| t > 0)
                        .map(|t| ((*downloaded_bytes as f64 / t as f64) * 100.0).clamp(0.0, 100.0))
                        .unwrap_or(0.0);
                    let pct_s = format!("{pct:.0}");
                    let text = if compact_pills {
                        format!("{pct:.0}%")
                    } else {
                        tr_fmt(lang, "update.pill_downloading", &[("pct", &pct_s)])
                    };
                    (
                        text,
                        true,
                        p.accent,
                        tr_fmt(lang, "update.downloading_pct", &[("pct", &pct_s)]),
                        false,
                    )
                }
                UpdateState::Verifying { .. } => {
                    let text = tr(lang, "update.pill_verifying").to_string();
                    (text.clone(), true, p.warning, text, false)
                }
                UpdateState::ReadyToInstall { release, .. } => {
                    let text = if compact_pills {
                        format!("v{}", release.version)
                    } else {
                        tr(lang, "update.pill_ready").to_string()
                    };
                    (
                        text,
                        true,
                        p.success,
                        tr_fmt(lang, "update.ready_badge", &[("version", &release.version)]),
                        false,
                    )
                }
                UpdateState::Error(err) => (
                    format!("v{cur_ver} !"),
                    true,
                    p.warning,
                    err.clone(),
                    true,
                ),
            };
            if status_pill_button(
                ui,
                Some(&pill_lbl),
                pill_active,
                pill_col,
                p,
                paint_update_icon,
            )
            .on_hover_text(tooltip)
            .clicked()
            {
                if check_on_click {
                    actions.push(UiAction::CheckForUpdates { manual: true });
                }
                actions.push(UiAction::OpenUpdateModal);
            }

            // Grid Tile Zoom slider when Grid view is active
            if show_grid_zoom {
                let mut zoom_val = {
                    let shared = shared_state(ui.ctx());
                    let z = shared.lock().unwrap().grid_zoom;
                    z
                };
                ui.add_space(4.0);
                let slider = ui
                    .add(
                        egui::Slider::new(&mut zoom_val, 0.75_f32..=1.60_f32)
                            .show_value(false)
                            .trailing_fill(true),
                    )
                    .on_hover_text(tr(lang, "status.tile_zoom"));
                if slider.changed() {
                    let shared = shared_state(ui.ctx());
                    shared.lock().unwrap().grid_zoom = zoom_val;
                }
                ui.label(
                    RichText::new(format!("{:.0}%", zoom_val * 100.0))
                        .small()
                        .monospace()
                        .color(p.text_muted),
                );
            }
        });
    });

    if !p.floating_islands() {
        let bar_rect = ui.max_rect();
        ui.painter().line_segment(
            [
                Pos2::new(bar_rect.left() - 8.0, bar_rect.top() - 1.0),
                Pos2::new(bar_rect.right() + 8.0, bar_rect.top() - 1.0),
            ],
            Stroke::new(1.0_f32, p.border_subtle),
        );
    }

    actions
}

fn status_pill_button(
    ui: &mut egui::Ui,
    label: Option<&str>,
    active: bool,
    icon_color: Color32,
    p: &ThemePalette,
    paint_icon: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let font_id = egui::TextStyle::Small.resolve(ui.style());
    let galley = label.map(|s| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), font_id, Color32::PLACEHOLDER)
    });
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);

    let icon_sz = 11.0_f32;
    let h = 20.0_f32;
    let w = if label.is_some() {
        7.0 + icon_sz + 4.0 + text_w + 7.0
    } else {
        24.0
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());

    let fill = if active {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    let stroke = if active {
        Stroke::new(1.2_f32, p.accent)
    } else {
        p.control_stroke()
    };
    let pill_r = CornerRadius::same(p.pill_radius());
    ui.painter().rect_filled(rect, pill_r, fill);
    ui.painter()
        .rect_stroke(rect, pill_r, stroke, egui::StrokeKind::Inside);

    let icon_rect = if label.is_some() {
        Rect::from_min_size(
            Pos2::new(rect.left() + 7.0, rect.center().y - icon_sz * 0.5),
            Vec2::splat(icon_sz),
        )
    } else {
        Rect::from_center_size(rect.center(), Vec2::splat(icon_sz))
    };
    paint_icon(ui.painter(), icon_rect, icon_color);

    if let Some(g) = galley {
        let text_col = if active || resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        };
        ui.painter().galley(
            Pos2::new(icon_rect.right() + 4.0, rect.center().y - g.size().y * 0.5),
            g,
            text_col,
        );
    }

    resp
}
