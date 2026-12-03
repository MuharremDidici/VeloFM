use crate::model::{format_bytes, tr, tr_fmt, DriveInfo, DragDropPolicy, Language, TagColor, WorkspaceSnapshot};
use crate::ui::icons::{
    icon_button, paint_drive_icon, paint_folder_icon, paint_known_folder_icon, paint_nav_icon,
    paint_sidebar_toggle_icon, paint_tag_dot, paint_trash_icon, paint_workspace_icon,
    KnownFolderKind, NavIconKind,
};
use crate::ui::pane::resolve_drop_is_copy;
use crate::ui::theme::ThemePalette;
use crate::ui::{shared_state, DragPathsPayload, UiAction, UiContextSnapshot};
use egui::{
    Align, Color32, CornerRadius, DragAndDrop, Layout, Pos2, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Renders the left navigation sidebar (Quick Access, Pinned, Drives, Directory Tree, Tags, Workspaces, Recycle Bin).
pub fn render_sidebar(
    ui: &mut egui::Ui,
    known_folders: &[(String, PathBuf)],
    drives: &[DriveInfo],
    pinned: &[crate::model::PinnedItem],
    workspaces: &[WorkspaceSnapshot],
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = snap.palette;
    let lang = snap.lang;
    let pane_id = snap.active_pane;

    let (collapsed, active_tag_filter, expanded, children_map, loading_set) = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        (
            g.sidebar_collapsed,
            g.active_tag_filter,
            Arc::clone(&g.tree_expanded),
            Arc::clone(&g.tree_children),
            Arc::clone(&g.tree_loading),
        )
    };

    if collapsed {
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            if icon_button(
                ui,
                Vec2::splat(24.0),
                true,
                false,
                p,
                |painter, r, col| {
                    paint_sidebar_toggle_icon(painter, r, true, col);
                },
            )
            .on_hover_text(tr(lang, "sidebar.expand"))
            .clicked()
            {
                let shared = shared_state(ui.ctx());
                shared.lock().unwrap().sidebar_collapsed = false;
            }
            ui.separator();
            for (key, path) in known_folders.iter().take(7) {
                let label = known_folder_label(lang, key);
                let kind = KnownFolderKind::from_key(key);
                let resp = icon_button(
                    ui,
                    Vec2::splat(26.0),
                    true,
                    false,
                    p,
                    |painter, r, col| {
                        paint_known_folder_icon(painter, r, kind, col, p);
                    },
                )
                .on_hover_text(label);
                if resp.clicked() {
                    actions.push(UiAction::Navigate {
                        pane_id,
                        path: path.clone(),
                    });
                }
                if resp.middle_clicked() {
                    actions.push(UiAction::OpenInNewTab {
                        pane_id,
                        path: path.clone(),
                    });
                }
            }
            ui.separator();
            for d in drives {
                let resp = icon_button(
                    ui,
                    Vec2::splat(26.0),
                    true,
                    false,
                    p,
                    |painter, r, _col| {
                        paint_drive_icon(painter, r, d.kind, p);
                    },
                )
                .on_hover_text(drive_display_title(lang, d));
                if resp.clicked() {
                    actions.push(UiAction::Navigate {
                        pane_id,
                        path: d.path.clone(),
                    });
                }
                if resp.middle_clicked() {
                    actions.push(UiAction::OpenInNewTab {
                        pane_id,
                        path: d.path.clone(),
                    });
                }
            }
        });
        return actions;
    }

    // Top collapse header
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr(lang, "sidebar.quick_access"))
                .small()
                .strong()
                .color(p.text_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(
                ui,
                Vec2::splat(20.0),
                true,
                false,
                p,
                |painter, r, col| {
                    paint_sidebar_toggle_icon(painter, r, false, col);
                },
            )
            .on_hover_text(tr(lang, "sidebar.collapse"))
            .clicked()
            {
                let shared = shared_state(ui.ctx());
                shared.lock().unwrap().sidebar_collapsed = true;
            }
        });
    });
    ui.add_space(4.0);

    ScrollArea::vertical()
        .id_salt("velofm_sidebar_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 1. Known Folders (with distinct icons, middle-click, context menu, and drop target)
            for (key, path) in known_folders {
                let label = known_folder_label(lang, key);
                let kind = KnownFolderKind::from_key(key);
                let resp = sidebar_known_folder_row(ui, label, kind, p);
                let is_pinned = pinned.iter().any(|pi| pi.path == *path);
                attach_folder_interactions(
                    ui,
                    &resp,
                    path,
                    pane_id,
                    is_pinned,
                    true,
                    snap,
                    &mut actions,
                );
            }

            ui.add_space(8.0);

            // 2. Pinned Folders (supports drop-to-pin, middle-click, and context menu)
            section_header(ui, tr(lang, "sidebar.pinned"), p);
            let pinned_drop_zone = ui.vertical(|ui| {
                if pinned.is_empty() {
                    ui.label(
                        RichText::new(tr(lang, "sidebar.empty_pinned"))
                            .small()
                            .color(p.text_muted),
                    );
                } else {
                    for item in pinned {
                        ui.horizontal(|ui| {
                            let avail = (ui.available_width() - 24.0).max(60.0);
                            ui.allocate_ui(Vec2::new(avail, 22.0), |ui| {
                                let resp = sidebar_folder_row(ui, &item.label, p.info, p);
                                attach_folder_interactions(
                                    ui,
                                    &resp,
                                    &item.path,
                                    pane_id,
                                    true,
                                    true,
                                    snap,
                                    &mut actions,
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Vec2::splat(18.0),
                                    true,
                                    false,
                                    p,
                                    |painter, r, col| {
                                        paint_nav_icon(painter, r, NavIconKind::Close, col);
                                    },
                                )
                                .on_hover_text(tr(lang, "action.unpin"))
                                .clicked()
                                {
                                    actions.push(UiAction::UnpinFolder(item.path.clone()));
                                }
                            });
                        });
                    }
                }
            });
            if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
                if pinned_drop_zone.response.hovered() {
                    ui.painter().rect_stroke(
                        pinned_drop_zone.response.rect,
                        CornerRadius::same(4),
                        Stroke::new(1.5_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                    if ui.input(|i| i.pointer.any_released()) {
                        for path in &payload.paths {
                            if path.is_dir() {
                                actions.push(UiAction::PinFolder(path.clone()));
                            }
                        }
                    }
                }
            }

            ui.add_space(8.0);

            // 3. Drives / This PC
            section_header(ui, tr(lang, "sidebar.drives"), p);
            for drive in drives {
                let resp = drive_row(ui, drive, lang, p);
                let is_pinned = pinned.iter().any(|pi| pi.path == drive.path);
                attach_folder_interactions(
                    ui,
                    &resp,
                    &drive.path,
                    pane_id,
                    is_pinned,
                    true,
                    snap,
                    &mut actions,
                );
            }

            ui.add_space(8.0);

            // 4. Lazy Expandable Directory Tree (zero-clone Arc reads)
            section_header(ui, tr(lang, "sidebar.tree"), p);
            for drive in drives {
                let root_label = format!(
                    "{} ({})",
                    if drive.label.is_empty() {
                        tr(lang, "sidebar.drive_fallback")
                    } else {
                        &drive.label
                    },
                    drive.letter
                );
                render_tree_node(
                    ui,
                    &drive.path,
                    &root_label,
                    0,
                    pane_id,
                    pinned,
                    &expanded,
                    &children_map,
                    &loading_set,
                    snap,
                    &mut actions,
                );
            }

            ui.add_space(8.0);

            // 5. Color Tags Filter
            ui.horizontal(|ui| {
                section_header(ui, tr(lang, "sidebar.tags"), p);
                if active_tag_filter.is_some() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr(lang, "tag.clear"))
                                        .small()
                                        .color(p.accent),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::FilterByTag(None));
                        }
                    });
                }
            });

            for tag in TagColor::ALL {
                let count = snap.tags.values().filter(|&&t| t == tag).count();
                let is_active = active_tag_filter == Some(tag);
                let label = tr(lang, tag.i18n_key());
                if tag_filter_row(ui, tag, label, count, is_active, p) {
                    let next = if is_active { None } else { Some(tag) };
                    actions.push(UiAction::FilterByTag(next));
                }
            }

            ui.add_space(8.0);

            // 6. Saved Workspaces
            ui.horizontal(|ui| {
                section_header(ui, tr(lang, "sidebar.workspaces"), p);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Vec2::splat(18.0),
                        true,
                        false,
                        p,
                        |painter, r, col| {
                            paint_nav_icon(painter, r, NavIconKind::Plus, col);
                        },
                    )
                    .on_hover_text(tr(lang, "sidebar.save_workspace"))
                    .clicked()
                    {
                        actions.push(UiAction::RequestSaveWorkspace);
                    }
                });
            });
            if workspaces.is_empty() {
                ui.label(
                    RichText::new(tr(lang, "sidebar.empty_workspaces"))
                        .small()
                        .color(p.text_muted),
                );
            } else {
                for ws in workspaces {
                    ui.horizontal(|ui| {
                        let avail = (ui.available_width() - 24.0).max(60.0);
                        ui.allocate_ui(Vec2::new(avail, 22.0), |ui| {
                            let resp = workspace_row(ui, &ws.name, p);
                            if resp.clicked() {
                                actions.push(UiAction::LoadWorkspace(ws.name.clone()));
                            }
                            resp.context_menu(|ui| {
                                if ui.button(tr(lang, "action.open")).clicked() {
                                    actions.push(UiAction::LoadWorkspace(ws.name.clone()));
                                    ui.close_menu();
                                }
                                if ui
                                    .button(
                                        RichText::new(tr(lang, "sidebar.delete_workspace"))
                                            .color(p.error),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::DeleteWorkspace(ws.name.clone()));
                                    ui.close_menu();
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(
                                ui,
                                Vec2::splat(18.0),
                                true,
                                false,
                                p,
                                |painter, r, col| {
                                    paint_nav_icon(painter, r, NavIconKind::Close, col);
                                },
                            )
                            .on_hover_text(tr(lang, "sidebar.delete_workspace"))
                            .clicked()
                            {
                                actions.push(UiAction::DeleteWorkspace(ws.name.clone()));
                            }
                        });
                    });
                }
            }

            ui.add_space(8.0);
            ui.separator();

            // 7. Recycle Bin Shortcut (vector trash icon)
            let rb_resp = recycle_bin_row(ui, tr(lang, "sidebar.recycle_bin"), p);
            if rb_resp.clicked() {
                actions.push(UiAction::OpenRecycleBin);
            }
            rb_resp.context_menu(|ui| {
                if ui.button(tr(lang, "action.open")).clicked() {
                    actions.push(UiAction::OpenRecycleBin);
                    ui.close_menu();
                }
                if ui
                    .button(
                        RichText::new(tr(lang, "sidebar.empty_recycle_bin")).color(p.error),
                    )
                    .clicked()
                {
                    actions.push(UiAction::EmptyRecycleBin);
                    ui.close_menu();
                }
            });
        });

    actions
}

fn section_header(ui: &mut egui::Ui, title: &str, p: &ThemePalette) {
    ui.add_space(2.0);
    ui.label(RichText::new(title).small().strong().color(p.text_muted));
}

#[allow(clippy::too_many_arguments)]
fn attach_folder_interactions(
    ui: &mut egui::Ui,
    resp: &Response,
    target_path: &Path,
    pane_id: usize,
    is_pinned: bool,
    accept_drop: bool,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let lang = snap.lang;
    let p = snap.palette;

    if resp.clicked() {
        actions.push(UiAction::Navigate {
            pane_id,
            path: target_path.to_path_buf(),
        });
    }
    if resp.middle_clicked() {
        actions.push(UiAction::OpenInNewTab {
            pane_id,
            path: target_path.to_path_buf(),
        });
    }

    resp.context_menu(|ui| {
        if ui.button(tr(lang, "action.open")).clicked() {
            actions.push(UiAction::Navigate {
                pane_id,
                path: target_path.to_path_buf(),
            });
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.open_new_tab")).clicked() {
            actions.push(UiAction::OpenInNewTab {
                pane_id,
                path: target_path.to_path_buf(),
            });
            ui.close_menu();
        }
        if snap.dual_pane && ui.button(tr(lang, "action.open_other_pane")).clicked() {
            actions.push(UiAction::Navigate {
                pane_id: 1 - pane_id,
                path: target_path.to_path_buf(),
            });
            ui.close_menu();
        }
        ui.separator();
        if is_pinned {
            if ui.button(tr(lang, "action.unpin")).clicked() {
                actions.push(UiAction::UnpinFolder(target_path.to_path_buf()));
                ui.close_menu();
            }
        } else if ui.button(tr(lang, "action.pin")).clicked() {
            actions.push(UiAction::PinFolder(target_path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.copy_path")).clicked() {
            actions.push(UiAction::CopyPathText(vec![target_path.to_path_buf()]));
            ui.close_menu();
        }
        if ui.button(tr(lang, "breadcrumb.open_terminal")).clicked() {
            actions.push(UiAction::OpenExternalTerminal(target_path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button(tr(lang, "action.reveal_explorer")).clicked() {
            actions.push(UiAction::RevealInExplorer(target_path.to_path_buf()));
            ui.close_menu();
        }
    });

    if accept_drop {
        handle_folder_drop_target(
            ui,
            resp,
            target_path,
            pane_id,
            snap.config.drag_drop_policy,
            p,
            actions,
        );
    }
}

fn handle_folder_drop_target(
    ui: &mut egui::Ui,
    resp: &Response,
    target_path: &Path,
    pane_id: usize,
    policy: DragDropPolicy,
    p: &ThemePalette,
    actions: &mut Vec<UiAction>,
) {
    if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
        let self_drop = payload
            .paths
            .iter()
            .all(|s| s == target_path || s.parent() == Some(target_path));
        if !self_drop && resp.hovered() {
            ui.painter().rect_stroke(
                resp.rect,
                CornerRadius::same(4),
                Stroke::new(1.5_f32, p.accent_hover),
                egui::StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released()) {
                let is_copy = resolve_drop_is_copy(ui.ctx(), policy, &payload.paths, target_path);
                if is_copy {
                    actions.push(UiAction::CopyItems {
                        pane_id,
                        sources: payload.paths.clone(),
                        dest_dir: target_path.to_path_buf(),
                    });
                } else {
                    actions.push(UiAction::MoveItems {
                        pane_id,
                        sources: payload.paths.clone(),
                        dest_dir: target_path.to_path_buf(),
                    });
                }
            }
        }
    }
}

fn sidebar_known_folder_row(
    ui: &mut egui::Ui,
    label: &str,
    kind: KnownFolderKind,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.center().y - 7.0),
        Vec2::splat(14.0),
    );
    let icon_col = match kind {
        KnownFolderKind::Desktop => p.info,
        KnownFolderKind::Downloads => p.success,
        KnownFolderKind::Documents => p.accent,
        KnownFolderKind::Pictures => Color32::from_rgb(0xBC, 0x8C, 0xFF),
        KnownFolderKind::Music => Color32::from_rgb(0xFB, 0x8F, 0x44),
        KnownFolderKind::Videos => p.warning,
        KnownFolderKind::Home => p.accent,
    };
    paint_known_folder_icon(ui.painter(), icon_rect, kind, icon_col, p);
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        p.text_primary,
    );
    resp
}

fn sidebar_folder_row(
    ui: &mut egui::Ui,
    label: &str,
    icon_color: Color32,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.center().y - 7.0),
        Vec2::splat(14.0),
    );
    paint_folder_icon(ui.painter(), icon_rect, icon_color, p.border_strong);
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        p.text_primary,
    );
    resp
}

fn workspace_row(ui: &mut egui::Ui, name: &str, p: &ThemePalette) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.center().y - 6.5),
        Vec2::splat(13.0),
    );
    paint_workspace_icon(ui.painter(), icon_rect, p.accent);
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );
    resp
}

fn recycle_bin_row(ui: &mut egui::Ui, label: &str, p: &ThemePalette) -> Response {
    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.center().y - 7.0),
        Vec2::splat(14.0),
    );
    paint_trash_icon(
        ui.painter(),
        icon_rect,
        if resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    resp
}

fn drive_display_title(lang: Language, drive: &DriveInfo) -> String {
    if drive.label.is_empty() {
        format!("{} ({})", tr(lang, "sidebar.local_disk"), drive.letter)
    } else {
        format!("{} ({})", drive.label, drive.letter)
    }
}

fn drive_row(
    ui: &mut egui::Ui,
    drive: &DriveInfo,
    lang: Language,
    p: &ThemePalette,
) -> Response {
    let has_capacity = drive.total_bytes > 0;
    let desired = Vec2::new(ui.available_width(), if has_capacity { 46.0 } else { 28.0 });
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), p.bg_hover);
    }

    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.top() + 5.0),
        Vec2::splat(16.0),
    );
    paint_drive_icon(ui.painter(), icon_rect, drive.kind, p);

    let title = drive_display_title(lang, drive);
    ui.painter().text(
        Pos2::new(icon_rect.right() + 6.0, rect.top() + 12.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );

    if has_capacity {
        // 4px capacity bar with recessed track + 1px visible border
        let bar_rect = Rect::from_min_max(
            Pos2::new(icon_rect.right() + 6.0, rect.top() + 23.0),
            Pos2::new(rect.right() - 6.0, rect.top() + 27.0),
        );
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::same(2), p.bg_recessed);
        ui.painter().rect_stroke(
            bar_rect,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, p.border_strong),
            egui::StrokeKind::Inside,
        );
        let frac = drive.used_fraction();
        if frac > 0.0 {
            let fill_w = (bar_rect.width() * frac).max(2.0);
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
            let bar_color = if frac > 0.92 {
                p.error
            } else if frac > 0.80 {
                p.warning
            } else {
                p.accent
            };
            ui.painter()
                .rect_filled(fill_rect, CornerRadius::same(2), bar_color);
        }

        // Inline free/total capacity label
        let cap_text = tr_fmt(
            lang,
            "sidebar.free_of",
            &[
                ("free", &format_bytes(drive.free_bytes)),
                ("total", &format_bytes(drive.total_bytes)),
            ],
        );
        ui.painter().text(
            Pos2::new(icon_rect.right() + 6.0, rect.top() + 36.0),
            egui::Align2::LEFT_CENTER,
            cap_text,
            egui::FontId::proportional(10.5),
            p.text_muted,
        );
    }

    resp
}

#[allow(clippy::too_many_arguments)]
fn render_tree_node(
    ui: &mut egui::Ui,
    path: &Path,
    label: &str,
    depth: usize,
    pane_id: usize,
    pinned: &[crate::model::PinnedItem],
    expanded: &HashSet<PathBuf>,
    children_map: &HashMap<PathBuf, Vec<PathBuf>>,
    loading_set: &HashSet<PathBuf>,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    if depth > 10 {
        return;
    }
    let p = snap.palette;
    let is_expanded = expanded.contains(path);
    let indent = depth as f32 * 12.0;
    let desired = Vec2::new(ui.available_width(), 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }

    let chevron_rect = Rect::from_min_size(
        Pos2::new(rect.left() + indent + 2.0, rect.top() + 2.0),
        Vec2::splat(16.0),
    );
    paint_nav_icon(
        ui.painter(),
        chevron_rect.shrink(3.0),
        if is_expanded {
            NavIconKind::ChevronDown
        } else {
            NavIconKind::ChevronRight
        },
        p.text_muted,
    );

    let icon_rect = Rect::from_min_size(
        Pos2::new(chevron_rect.right() + 2.0, rect.center().y - 6.0),
        Vec2::splat(12.0),
    );
    let folder_col = if snap.config.show_folder_icons_color {
        Color32::from_rgb(0xE8, 0xB3, 0x49)
    } else {
        p.text_secondary
    };
    paint_folder_icon(ui.painter(), icon_rect, folder_col, p.border_strong);

    ui.painter().text(
        Pos2::new(icon_rect.right() + 5.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );

    let chevron_hit = resp.clicked()
        && resp
            .interact_pointer_pos()
            .is_some_and(|pos| pos.x <= chevron_rect.right() + 2.0);

    if chevron_hit {
        let shared = shared_state(ui.ctx());
        let mut g = shared.lock().unwrap();
        let path_buf = path.to_path_buf();
        let now_expanded = g.toggle_tree_expanded(&path_buf);
        if now_expanded
            && !g.tree_children.contains_key(path)
            && !g.tree_loading.contains(path)
        {
            g.mark_tree_loading(path_buf.clone());
            actions.push(UiAction::LoadTreeChildren(path_buf));
        }
    } else {
        let is_pinned = pinned.iter().any(|pi| pi.path == path);
        attach_folder_interactions(
            ui,
            &resp,
            path,
            pane_id,
            is_pinned,
            true,
            snap,
            actions,
        );
    }

    if is_expanded {
        if loading_set.contains(path) {
            ui.horizontal(|ui| {
                ui.add_space(indent + 22.0);
                ui.label(RichText::new("...").small().color(p.text_muted));
            });
        } else if let Some(children) = children_map.get(path) {
            for child in children.iter().take(60) {
                let child_name = child
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| child.display().to_string());
                render_tree_node(
                    ui,
                    child,
                    &child_name,
                    depth + 1,
                    pane_id,
                    pinned,
                    expanded,
                    children_map,
                    loading_set,
                    snap,
                    actions,
                );
            }
        }
    }
}

fn tag_filter_row(
    ui: &mut egui::Ui,
    tag: TagColor,
    label: &str,
    count: usize,
    active: bool,
    p: &ThemePalette,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    paint_tag_dot(
        ui.painter(),
        Pos2::new(rect.left() + 11.0, rect.center().y),
        5.0,
        tag,
        p.border,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 23.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if active {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    if count > 0 {
        ui.painter().text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            egui::FontId::proportional(11.5),
            p.text_muted,
        );
    }
    resp.clicked()
}

fn known_folder_label(lang: Language, key: &str) -> &'static str {
    match key {
        "folder.desktop" => tr(lang, "folder.desktop"),
        "folder.downloads" => tr(lang, "folder.downloads"),
        "folder.documents" => tr(lang, "folder.documents"),
        "folder.pictures" => tr(lang, "folder.pictures"),
        "folder.music" => tr(lang, "folder.music"),
        "folder.videos" => tr(lang, "folder.videos"),
        _ => tr(lang, "folder.home"),
    }
}
