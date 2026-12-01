use crate::model::{format_bytes, tr, ActiveTool, DriveInfo, TransferState};
use crate::ui::{shared_state, PaneState, UiAction, UiContextSnapshot};
use egui::{Align, Color32, CornerRadius, Frame, Id, Layout, Margin, RichText, Stroke};

/// Renders the bottom status bar (item counts, selection summary, free space, git branch, scan latency, transfer pill, terminal toggle).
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

    let (scan_ms, show_transfer_popup, shelf_count, shelf_open, terminal_open, clip_count, clip_is_cut) = {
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
        )
    };

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        // 1. O(1) Cached Item count
        let total = tab.entries.len();
        let shown = tab.filtered_indices.len();
        let dir_count = tab.dir_count;
        let file_count = tab.file_count;
        let item_summary = if shown == total {
            format!(
                "{total} {} ({dir_count} {}, {file_count} {})",
                tr(lang, "status.items"),
                tr(lang, "kind.folder").to_ascii_lowercase(),
                tr(lang, "kind.file").to_ascii_lowercase(),
            )
        } else {
            format!("{shown} / {total} {}", tr(lang, "status.items"))
        };
        ui.label(RichText::new(item_summary).small().color(p.text_secondary));

        ui.separator();

        // 2. O(1) Cached Selected count & bytes
        let sel_count = tab.selected.len();
        if sel_count > 0 {
            let sel_bytes = tab.selected_bytes;
            let sel_text = if sel_bytes > 0 {
                format!("{sel_count} {} ({})", tr(lang, "status.selected"), format_bytes(sel_bytes))
            } else {
                format!("{sel_count} {}", tr(lang, "status.selected"))
            };
            ui.label(RichText::new(sel_text).small().strong().color(p.accent));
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
                (format!("✂ {clip_count} {}", tr(lang, "status.cut")), p.warning)
            } else {
                (format!("📋 {clip_count} {}", tr(lang, "status.copied")), p.info)
            };
            ui.label(RichText::new(clip_txt).small().color(clip_col));
        }

        // 3. Active drive free space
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

        // 4. Dual-Pane Commander quick buttons
        if snap.dual_pane {
            ui.separator();
            if ui
                .small_button(format!("F5 {}", tr(lang, "action.copy_to_other")))
                .clicked()
            {
                actions.push(UiAction::CopyToOtherPane);
            }
            if ui
                .small_button(format!("Shift+F6 {}", tr(lang, "action.move_to_other")))
                .clicked()
            {
                actions.push(UiAction::MoveToOtherPane);
            }
            if ui
                .small_button(format!("⇄ {}", tr(lang, "tool.dir_diff")))
                .clicked()
            {
                actions.push(UiAction::OpenTool(ActiveTool::DirDiff));
            }
        }

        // Right-aligned pills: Terminal toggle, Shelf toggle, Transfer progress pill, Scan latency, Git branch
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Terminal toggle pill
            let term_pill = egui::Button::new(
                RichText::new(format!(">_ {}", tr(lang, "terminal.title")))
                    .small()
                    .color(if terminal_open { p.accent } else { p.text_primary }),
            )
            .fill(if terminal_open {
                p.bg_selected
            } else {
                p.bg_elevated
            })
            .stroke(Stroke::new(
                1.0_f32,
                if terminal_open { p.accent } else { p.border },
            ))
            .corner_radius(CornerRadius::same(10));
            if ui.add(term_pill).on_hover_text("Ctrl+`").clicked() {
                actions.push(UiAction::ToggleTerminal);
            }

            // Staging File Shelf pill
            let shelf_lbl = if shelf_count > 0 {
                format!("📌 {} ({shelf_count})", tr(lang, "tool.shelf"))
            } else {
                format!("📌 {}", tr(lang, "tool.shelf"))
            };
            let shelf_pill = egui::Button::new(RichText::new(shelf_lbl).small().color(
                if shelf_open || shelf_count > 0 {
                    p.accent
                } else {
                    p.text_secondary
                },
            ))
            .fill(if shelf_open { p.bg_selected } else { p.bg_elevated })
            .stroke(Stroke::new(
                1.0_f32,
                if shelf_open || shelf_count > 0 { p.accent } else { p.border },
            ))
            .corner_radius(CornerRadius::same(10));
            if ui.add(shelf_pill).on_hover_text("Ctrl+B / Ctrl+Shift+B").clicked() {
                actions.push(UiAction::ShelfToggle);
            }

            // Active transfer progress pill (clickable)
            let active_job = snap.transfers.iter().find(|j| {
                matches!(
                    j.state,
                    TransferState::Running
                        | TransferState::Paused
                        | TransferState::WaitingConflict
                        | TransferState::Queued
                )
            });
            let (pill_label, pill_color) = if let Some(job) = active_job {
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
                (
                    format!("{}: {pct:.0}% ({mb_s:.1} MB/s{eta})", tr(lang, "transfer.queue")),
                    p.accent,
                )
            } else if !snap.transfers.is_empty() {
                (
                    format!("{}: {}", tr(lang, "transfer.queue"), snap.transfers.len()),
                    p.success,
                )
            } else {
                (
                    format!("{}: {}", tr(lang, "transfer.queue"), tr(lang, "transfer.idle")),
                    p.text_muted,
                )
            };

            let tr_btn = egui::Button::new(RichText::new(pill_label).small().color(pill_color))
                .fill(p.bg_elevated)
                .stroke(Stroke::new(
                    1.0_f32,
                    if active_job.is_some() { p.accent } else { p.border },
                ))
                .corner_radius(CornerRadius::same(10));
            let tr_resp = ui.add(tr_btn);
            if tr_resp.clicked() {
                let shared = shared_state(ui.ctx());
                let mut g = shared.lock().unwrap();
                g.show_transfer_popup = !g.show_transfer_popup;
            }

            if show_transfer_popup {
                let popup_pos = tr_resp.rect.left_top() - egui::vec2(260.0, 210.0);
                egui::Area::new(Id::new("velofm_transfer_popup"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(egui::pos2(popup_pos.x.max(12.0), popup_pos.y.max(48.0)))
                    .show(ui.ctx(), |ui| {
                        Frame::popup(ui.style())
                            .fill(p.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_min_width(340.0);
                                ui.set_max_height(200.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr(lang, "transfer.queue"))
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("×").clicked() {
                                            let shared = shared_state(ui.ctx());
                                            shared.lock().unwrap().show_transfer_popup = false;
                                        }
                                    });
                                });
                                ui.separator();
                                if snap.transfers.is_empty() {
                                    ui.label(
                                        RichText::new(tr(lang, "transfer.idle"))
                                            .small()
                                            .color(p.text_muted),
                                    );
                                } else {
                                    egui::ScrollArea::vertical().show(ui, |ui| {
                                        for job in snap.transfers.iter().rev().take(8) {
                                            let frac = if job.bytes_total > 0 {
                                                (job.bytes_done as f32 / job.bytes_total as f32)
                                                    .clamp(0.0, 1.0)
                                            } else if job.state == TransferState::Completed {
                                                1.0
                                            } else {
                                                0.0
                                            };
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "#{} {:?} ({:?})",
                                                        job.id, job.kind, job.state
                                                    ))
                                                    .small()
                                                    .color(p.text_primary),
                                                );
                                                if job.state == TransferState::Running {
                                                    if ui.small_button(tr(lang, "transfer.pause")).clicked() {
                                                        actions.push(UiAction::PauseTransfer(job.id));
                                                    }
                                                    if ui.small_button(tr(lang, "transfer.cancel")).clicked() {
                                                        actions.push(UiAction::CancelTransfer(job.id));
                                                    }
                                                } else if job.state == TransferState::Paused {
                                                    if ui.small_button(tr(lang, "transfer.resume")).clicked() {
                                                        actions.push(UiAction::ResumeTransfer(job.id));
                                                    }
                                                    if ui.small_button(tr(lang, "transfer.cancel")).clicked() {
                                                        actions.push(UiAction::CancelTransfer(job.id));
                                                    }
                                                }
                                            });
                                            ui.add(egui::ProgressBar::new(frac).show_percentage());
                                            ui.add_space(4.0);
                                        }
                                    });
                                }
                            });
                    });
            }

            // Scan latency badge
            if let Some(ms) = scan_ms {
                Frame::new()
                    .fill(p.bg_secondary)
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

            // Git branch pill
            if let Some(branch) = &tab.git_branch {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(
                        p.accent.r(),
                        p.accent.g(),
                        p.accent.b(),
                        28,
                    ))
                    .stroke(Stroke::new(1.0_f32, p.accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(6, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("⎇ {branch}"))
                                .small()
                                .color(p.accent),
                        );
                    });
            }
        });
    });

    actions
}
