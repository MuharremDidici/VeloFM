use crate::model::{
    format_bytes, tr, tr_fmt, DragDropPolicy, DriveInfo, DriveKind, Language, TagColor,
    WorkspaceSnapshot,
};
use crate::ui::icons::{
    icon_button, paint_drive_icon, paint_folder_icon, paint_known_folder_icon, paint_linux_icon,
    paint_nav_icon, paint_network_icon, paint_server_icon, paint_sidebar_toggle_icon,
    paint_tag_dot, paint_this_pc_icon, paint_trash_icon, paint_workspace_icon, KnownFolderKind,
    NavIconKind,
};
use crate::ui::pane::resolve_drop_is_copy;
use crate::ui::theme::{with_alpha, ThemePalette};
use crate::ui::{
    shared_state, DragPathsPayload, NetworkHubTab, UiAction, UiContextSnapshot, VirtualView,
};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, DragAndDrop, FontId, Id, Layout, Pos2, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, Vec2,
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

    let (
        collapsed,
        active_tag_filter,
        expanded,
        children_map,
        loading_set,
        active_path,
        active_virtual,
        wsl_distros,
        collapsed_sections,
    ) = {
        let shared = shared_state(ui.ctx());
        let g = shared.lock().unwrap();
        (
            g.sidebar_collapsed,
            g.active_tag_filter,
            Arc::clone(&g.tree_expanded),
            Arc::clone(&g.tree_children),
            Arc::clone(&g.tree_loading),
            g.active_pane_path.clone(),
            g.active_pane_virtual,
            g.wsl_distros.clone(),
            g.collapsed_sidebar_sections.clone(),
        )
    };

    if collapsed {
        ScrollArea::vertical()
            .id_salt("velofm_sidebar_rail_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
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
                    let is_pc_active = active_virtual == Some(VirtualView::ThisPc);
                    if icon_button(
                        ui,
                        Vec2::splat(26.0),
                        true,
                        is_pc_active,
                        p,
                        |painter, r, col| {
                            paint_this_pc_icon(painter, r, if is_pc_active { p.accent } else { col });
                        },
                    )
                    .on_hover_text(tr(lang, "nav.this_pc"))
                    .clicked()
                    {
                        actions.push(UiAction::OpenThisPc(pane_id));
                    }
                    for (key, path) in known_folders.iter().take(7) {
                        let label = known_folder_label(lang, key);
                        let kind = KnownFolderKind::from_key(key);
                        let is_active_row = active_virtual.is_none()
                            && crate::fs_core::watcher::paths_equal_ci(&active_path, path);
                        let resp = icon_button(
                            ui,
                            Vec2::splat(26.0),
                            true,
                            is_active_row,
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
                        let is_active_drive = active_virtual.is_none()
                            && crate::fs_core::watcher::paths_equal_ci(&active_path, &d.path);
                        let resp = icon_button(
                            ui,
                            Vec2::splat(26.0),
                            true,
                            is_active_drive,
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
                    ui.separator();
                    if icon_button(
                        ui,
                        Vec2::splat(26.0),
                        true,
                        false,
                        p,
                        |painter, r, col| {
                            paint_trash_icon(painter, r, col);
                        },
                    )
                    .on_hover_text(tr(lang, "sidebar.recycle_bin"))
                    .clicked()
                    {
                        actions.push(UiAction::OpenRecycleBin);
                    }
                });
            });
        return actions;
    }

    // Top collapse header
    let quick_collapsed = collapsed_sections.contains("quick_access");
    ui.horizontal(|ui| {
        collapsible_section_header(
            ui,
            "quick_access",
            tr(lang, "sidebar.quick_access"),
            quick_collapsed,
            p,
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
            if !quick_collapsed {
                // 0. This PC Overview row
                let is_this_pc = active_virtual == Some(VirtualView::ThisPc);
                let pc_resp = sidebar_this_pc_row(ui, tr(lang, "nav.this_pc"), is_this_pc, p);
                if pc_resp.clicked() {
                    actions.push(UiAction::OpenThisPc(pane_id));
                }
                pc_resp.context_menu(|ui| {
                    if ui.button(tr(lang, "action.open")).clicked() {
                        actions.push(UiAction::OpenThisPc(pane_id));
                        ui.close_menu();
                    }
                    if ui.button(tr(lang, "net.hub_title")).clicked() {
                        actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Connect));
                        ui.close_menu();
                    }
                    if ui.button(tr(lang, "nav.refresh")).clicked() {
                        actions.push(UiAction::RefreshPane(pane_id));
                        ui.close_menu();
                    }
                });
                ui.add_space(4.0);

                // 1. Known Folders (with distinct icons, active highlight, middle-click, context menu, and drop target)
                for (key, path) in known_folders {
                    let label = known_folder_label(lang, key);
                    let kind = KnownFolderKind::from_key(key);
                    let is_active_row = active_virtual.is_none()
                        && crate::fs_core::watcher::paths_equal_ci(&active_path, path);
                    let resp = sidebar_known_folder_row(ui, label, kind, is_active_row, p);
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
            }

            // 2. Pinned Folders (supports drop-to-pin, middle-click, and context menu)
            let pinned_collapsed = collapsed_sections.contains("pinned");
            collapsible_section_header(ui, "pinned", tr(lang, "sidebar.pinned"), pinned_collapsed, p);
            if !pinned_collapsed {
                let pinned_drop_zone = ui.vertical(|ui| {
                    if pinned.is_empty() {
                        ui.label(
                            RichText::new(tr(lang, "sidebar.empty_pinned"))
                                .small()
                                .color(p.text_muted),
                        );
                    } else {
                        for item in pinned {
                            let is_active_pin = active_virtual.is_none()
                                && crate::fs_core::watcher::paths_equal_ci(&active_path, &item.path);
                            ui.horizontal(|ui| {
                                let avail = (ui.available_width() - 24.0).max(60.0);
                                ui.allocate_ui(Vec2::new(avail, 22.0), |ui| {
                                    let resp = sidebar_folder_row(ui, &item.label, p.info, is_active_pin, p);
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
            }

            ui.add_space(8.0);

            // 3. Drives / This PC
            let drives_collapsed = collapsed_sections.contains("drives");
            collapsible_section_header(ui, "drives", tr(lang, "sidebar.drives"), drives_collapsed, p);
            if !drives_collapsed {
                for drive in drives {
                    let is_active_drive = active_virtual.is_none()
                        && crate::fs_core::watcher::paths_equal_ci(&active_path, &drive.path);
                    let resp = drive_row(ui, drive, lang, is_active_drive, p);
                    let is_pinned = pinned.iter().any(|pi| pi.path == drive.path);
                    if drive.kind == DriveKind::Network {
                        if resp.clicked() {
                            actions.push(UiAction::Navigate {
                                pane_id,
                                path: drive.path.clone(),
                            });
                        }
                        if resp.middle_clicked() {
                            actions.push(UiAction::OpenInNewTab {
                                pane_id,
                                path: drive.path.clone(),
                            });
                        }
                        resp.context_menu(|ui| {
                            if ui.button(tr(lang, "action.open")).clicked() {
                                actions.push(UiAction::Navigate {
                                    pane_id,
                                    path: drive.path.clone(),
                                });
                                ui.close_menu();
                            }
                            if ui.button(tr(lang, "action.open_new_tab")).clicked() {
                                actions.push(UiAction::OpenInNewTab {
                                    pane_id,
                                    path: drive.path.clone(),
                                });
                                ui.close_menu();
                            }
                            if let Some(ref unc) = drive.remote_target {
                                if ui.button(tr(lang, "net.copy_unc")).clicked() {
                                    ui.ctx().copy_text(unc.clone());
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui
                                .button(RichText::new(tr(lang, "net.disconnect")).color(p.error))
                                .clicked()
                            {
                                actions.push(UiAction::DisconnectNetworkDrive {
                                    target: drive.letter.clone(),
                                    force: false,
                                });
                                ui.close_menu();
                            }
                        });
                        handle_folder_drop_target(
                            ui,
                            &resp,
                            &drive.path,
                            pane_id,
                            snap.config.drag_drop_policy,
                            p,
                            &mut actions,
                        );
                    } else {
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
                }
            }

            ui.add_space(8.0);

            // 3b. Network & Remote Connections (Saved SMB/WebDAV/FTP/SFTP + WSL + LAN Discovery)
            let net_collapsed = collapsed_sections.contains("network");
            ui.horizontal(|ui| {
                collapsible_section_header(
                    ui,
                    "network",
                    tr(lang, "net.sidebar_section"),
                    net_collapsed,
                    p,
                );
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
                    .on_hover_text(tr(lang, "net.hub_title"))
                    .clicked()
                    {
                        actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Connect));
                    }
                });
            });
            if !net_collapsed {
                for loc in &snap.config.saved_network_locations {
                    let title = if loc.name.trim().is_empty() {
                        loc.host.as_str()
                    } else {
                        loc.name.as_str()
                    };
                    let resp = network_bookmark_row(ui, title, loc.protocol, p);
                    if resp.clicked() {
                        actions.push(UiAction::ConnectNetworkLocation(loc.clone()));
                    }
                    resp.context_menu(|ui| {
                        if ui.button(tr(lang, "net.connect_open")).clicked() {
                            actions.push(UiAction::ConnectNetworkLocation(loc.clone()));
                            ui.close_menu();
                        }
                        if ui
                            .button(
                                RichText::new(tr(lang, "network.remove_saved")).color(p.error),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::RemoveSavedNetworkLocation(loc.id.clone()));
                            ui.close_menu();
                        }
                    });
                }
                for distro in &wsl_distros {
                    let is_active_wsl = active_virtual.is_none()
                        && crate::fs_core::watcher::paths_equal_ci(&active_path, &distro.unc_path);
                    let resp = wsl_distro_row(ui, &distro.name, is_active_wsl, p);
                    if resp.clicked() {
                        actions.push(UiAction::Navigate {
                            pane_id,
                            path: distro.unc_path.clone(),
                        });
                    } else if resp.middle_clicked() {
                        actions.push(UiAction::OpenInNewTab {
                            pane_id,
                            path: distro.unc_path.clone(),
                        });
                    }
                    resp.context_menu(|ui| {
                        if ui.button(tr(lang, "action.open")).clicked() {
                            actions.push(UiAction::Navigate {
                                pane_id,
                                path: distro.unc_path.clone(),
                            });
                            ui.close_menu();
                        }
                        if ui.button(tr(lang, "action.open_new_tab")).clicked() {
                            actions.push(UiAction::OpenInNewTab {
                                pane_id,
                                path: distro.unc_path.clone(),
                            });
                            ui.close_menu();
                        }
                        if ui.button(tr(lang, "action.copy_path")).clicked() {
                            actions.push(UiAction::CopyPathText(vec![distro.unc_path.clone()]));
                            ui.close_menu();
                        }
                        if ui.button(tr(lang, "action.open_ext_terminal")).clicked() {
                            actions.push(UiAction::OpenExternalTerminalAt(distro.unc_path.clone()));
                            ui.close_menu();
                        }
                    });
                }
                let lan_resp = lan_browse_row(ui, tr(lang, "net.browse_lan"), p);
                if lan_resp.clicked() {
                    actions.push(UiAction::OpenNetworkHub(NetworkHubTab::Discover));
                }
            }

            ui.add_space(8.0);

            // 4. Lazy Expandable Directory Tree (zero-clone Arc reads)
            let tree_collapsed = collapsed_sections.contains("tree");
            collapsible_section_header(ui, "tree", tr(lang, "sidebar.tree"), tree_collapsed, p);
            if !tree_collapsed {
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
                        &active_path,
                        active_virtual,
                        snap,
                        &mut actions,
                    );
                }
            }

            ui.add_space(8.0);

            // 5. Color Tags Filter
            let tags_collapsed = collapsed_sections.contains("tags");
            ui.horizontal(|ui| {
                collapsible_section_header(ui, "tags", tr(lang, "sidebar.tags"), tags_collapsed, p);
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
            if !tags_collapsed {
                for tag in TagColor::ALL {
                    let count = snap.tags.values().filter(|&&t| t == tag).count();
                    let is_active = active_tag_filter == Some(tag);
                    let label = tr(lang, tag.i18n_key());
                    if tag_filter_row(ui, tag, label, count, is_active, p) {
                        let next = if is_active { None } else { Some(tag) };
                        actions.push(UiAction::FilterByTag(next));
                    }
                }
            }

            ui.add_space(8.0);

            // 6. Saved Workspaces
            let ws_collapsed = collapsed_sections.contains("workspaces");
            ui.horizontal(|ui| {
                collapsible_section_header(
                    ui,
                    "workspaces",
                    tr(lang, "sidebar.workspaces"),
                    ws_collapsed,
                    p,
                );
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
            if !ws_collapsed {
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
            }

            ui.add_space(8.0);
            ui.separator();

            // 7. Recycle Bin Shortcut (vector trash icon + drag-drop-to-trash)
            let rb_resp = recycle_bin_row(ui, tr(lang, "sidebar.recycle_bin"), p);
            if rb_resp.clicked() {
                actions.push(UiAction::OpenRecycleBin);
            }
            if let Some(payload) = DragAndDrop::payload::<DragPathsPayload>(ui.ctx()) {
                if !payload.paths.is_empty() && rb_resp.hovered() {
                    ui.painter().rect_filled(
                        rb_resp.rect,
                        CornerRadius::same(4),
                        with_alpha(p.error, 26),
                    );
                    ui.painter().rect_stroke(
                        rb_resp.rect,
                        CornerRadius::same(4),
                        Stroke::new(1.5_f32, p.error),
                        egui::StrokeKind::Inside,
                    );
                    if ui.input(|i| i.pointer.any_released()) {
                        actions.push(UiAction::RequestDelete {
                            paths: payload.paths.clone(),
                            permanent: false,
                        });
                    }
                }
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

fn collapsible_section_header(
    ui: &mut egui::Ui,
    section_key: &'static str,
    title: &str,
    collapsed: bool,
    p: &ThemePalette,
) {
    ui.add_space(2.0);
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (chev_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            paint_nav_icon(
                ui.painter(),
                chev_r,
                if collapsed {
                    NavIconKind::ChevronRight
                } else {
                    NavIconKind::ChevronDown
                },
                p.text_muted,
            );
            ui.add(
                egui::Label::new(RichText::new(title).small().strong().color(p.text_muted))
                    .truncate()
                    .selectable(false),
            );
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        let shared = shared_state(ui.ctx());
        let mut g = shared.lock().unwrap();
        if !g.collapsed_sidebar_sections.remove(section_key) {
            g.collapsed_sidebar_sections.insert(section_key);
        }
    }
}

fn paint_truncated_text(
    painter: &egui::Painter,
    x: f32,
    y_center: f32,
    max_right: f32,
    text: &str,
    font_id: FontId,
    color: Color32,
) {
    let max_w = (max_right - x).max(16.0);
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat {
            font_id,
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    painter.galley(
        Pos2::new(x, y_center - galley.size().y * 0.5),
        galley,
        color,
    );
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

fn paint_active_accent_bar(painter: &egui::Painter, rect: Rect, p: &ThemePalette) {
    let bar = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 3.0),
        Pos2::new(rect.left() + 3.0, rect.bottom() - 3.0),
    );
    painter.rect_filled(bar, CornerRadius::same(2), p.accent);
}

fn sidebar_this_pc_row(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
        paint_active_accent_bar(ui.painter(), rect, p);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 7.0),
        Vec2::splat(14.0),
    );
    paint_this_pc_icon(ui.painter(), icon_rect, p.accent);
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 6.0,
        label,
        egui::FontId::proportional(13.0),
        p.text_primary,
    );
    resp
}

fn network_bookmark_row(
    ui: &mut egui::Ui,
    label: &str,
    protocol: crate::model::RemoteProtocol,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 6.5),
        Vec2::splat(13.0),
    );
    if matches!(
        protocol,
        crate::model::RemoteProtocol::Smb | crate::model::RemoteProtocol::WebDav
    ) {
        paint_server_icon(ui.painter(), icon_rect, p.info, p);
    } else {
        paint_network_icon(ui.painter(), icon_rect, p.accent);
    }
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 42.0,
        label,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 6.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        protocol.badge(),
        egui::FontId::monospace(9.5),
        p.accent,
    );
    resp
}

fn wsl_distro_row(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
        paint_active_accent_bar(ui.painter(), rect, p);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 6.5),
        Vec2::splat(13.0),
    );
    paint_linux_icon(ui.painter(), icon_rect, p.warning);
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 6.0,
        label,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );
    resp
}

fn lan_browse_row(ui: &mut egui::Ui, label: &str, p: &ThemePalette) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 6.5),
        Vec2::splat(13.0),
    );
    paint_network_icon(ui.painter(), icon_rect, p.text_secondary);
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 6.0,
        label,
        egui::FontId::proportional(12.0),
        if resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    resp
}

fn sidebar_known_folder_row(
    ui: &mut egui::Ui,
    label: &str,
    kind: KnownFolderKind,
    active: bool,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
        paint_active_accent_bar(ui.painter(), rect, p);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 7.0),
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
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 6.0,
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
    active: bool,
    p: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
        paint_active_accent_bar(ui.painter(), rect, p);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 7.0),
        Vec2::splat(14.0),
    );
    paint_folder_icon(ui.painter(), icon_rect, icon_color, p.border_strong);
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 4.0,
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
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 4.0,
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
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.center().y,
        rect.right() - 6.0,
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
    active: bool,
    p: &ThemePalette,
) -> Response {
    let has_capacity = drive.total_bytes > 0;
    let has_unc = drive.remote_target.is_some();
    let h = if has_capacity && has_unc {
        56.0
    } else if has_capacity {
        46.0
    } else if has_unc {
        38.0
    } else {
        28.0
    };
    let desired = Vec2::new(ui.available_width(), h);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), p.bg_selected);
        paint_active_accent_bar(ui.painter(), rect, p);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), p.bg_hover);
    }

    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.top() + 5.0),
        Vec2::splat(16.0),
    );
    paint_drive_icon(ui.painter(), icon_rect, drive.kind, p);

    let title = drive_display_title(lang, drive);
    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 6.0,
        rect.top() + 12.0,
        rect.right() - 6.0,
        &title,
        egui::FontId::proportional(12.5),
        p.text_primary,
    );

    let mut y_cursor = rect.top() + 23.0;
    if let Some(ref unc) = drive.remote_target {
        paint_truncated_text(
            ui.painter(),
            icon_rect.right() + 6.0,
            y_cursor + 3.0,
            rect.right() - 6.0,
            unc,
            egui::FontId::monospace(10.0),
            p.info,
        );
        y_cursor += 12.0;
    }

    if has_capacity {
        // Inset 5px rounded capacity bar (warning >= 85%, critical >= 95%)
        let bar_rect = Rect::from_min_max(
            Pos2::new(icon_rect.right() + 6.0, y_cursor),
            Pos2::new(rect.right() - 8.0, y_cursor + 5.0),
        );
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::same(2), p.bg_recessed);
        let frac = drive.used_fraction();
        if frac > 0.0 {
            let fill_w = (bar_rect.width() * frac).max(3.0);
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
            let bar_color = if frac >= 0.95 {
                p.error
            } else if frac >= 0.85 {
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
        paint_truncated_text(
            ui.painter(),
            icon_rect.right() + 6.0,
            y_cursor + 14.0,
            rect.right() - 6.0,
            &cap_text,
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
    active_path: &Path,
    active_virtual: Option<VirtualView>,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    if depth > 10 {
        return;
    }
    let p = snap.palette;
    let is_expanded = expanded.contains(path);
    let is_active = active_virtual.is_none()
        && crate::fs_core::watcher::paths_equal_ci(active_path, path);
    let indent = depth as f32 * 12.0;
    let desired = Vec2::new(ui.available_width(), 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if is_active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_selected);
        paint_active_accent_bar(ui.painter(), rect, p);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.bg_hover);
    }

    let chevron_rect = Rect::from_min_size(
        Pos2::new(rect.left() + indent + 4.0, rect.top() + 2.0),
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

    paint_truncated_text(
        ui.painter(),
        icon_rect.right() + 5.0,
        rect.center().y,
        rect.right() - 4.0,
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
            let limit_id = Id::new(("velofm_tree_limit", path));
            let limit = ui
                .ctx()
                .data(|d| d.get_temp::<usize>(limit_id))
                .unwrap_or(60);
            for child in children.iter().take(limit) {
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
                    active_path,
                    active_virtual,
                    snap,
                    actions,
                );
            }
            if children.len() > limit {
                let rem = (children.len() - limit).to_string();
                let more_txt = tr_fmt(snap.lang, "sidebar.show_more", &[("count", &rem)]);
                ui.horizontal(|ui| {
                    ui.add_space(indent + 20.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new(more_txt).small().color(p.accent))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(limit_id, limit + 100);
                        });
                    }
                });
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
    let right_reserve = if count > 0 { 32.0 } else { 8.0 };
    paint_truncated_text(
        ui.painter(),
        rect.left() + 23.0,
        rect.center().y,
        rect.right() - right_reserve,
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
