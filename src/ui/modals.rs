use crate::model::{
    format_bytes, tr, AppConfig, ConflictAction, EntryKind, FileAttributes, FileEntry,
    FileHashes, Language, RecycleItem, ThemeKind, TransferConflict, TransferJob, TransferKind,
    TransferState, UiDensity,
};
use crate::ui::theme::ThemePalette;
use crate::ui::{ActiveModal, UiAction, UiContextSnapshot};
use egui::{
    Align, Color32, CornerRadius, Id, Key, Margin, RichText, ScrollArea, Stroke, Ui, Vec2,
};
use std::collections::HashSet;
use std::path::PathBuf;

fn l10n(lang: Language, en: &'static str, tr_text: &'static str) -> &'static str {
    match lang {
        Language::En => en,
        Language::Tr => tr_text,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Appearance,
    System,
    Shortcuts,
    About,
}

/// Renders active modal dialogs (Properties, ConfirmDelete, NewFolder, Rename, Conflict, Settings, Shortcuts)
/// as well as the floating Transfer Queue panel when transfers are present.
pub fn render_modals(
    ctx: &egui::Context,
    modal: &mut Option<ActiveModal>,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    // Render floating Transfer Progress Queue when requested from status bar or when transfers exist
    let show_popup = crate::ui::shared_state(ctx)
        .lock()
        .map(|s| s.show_transfer_popup)
        .unwrap_or(false);
    if show_popup || !snap.transfers.is_empty() {
        render_transfer_queue(ctx, snap.transfers, show_popup, snap, &mut actions);
    }

    let Some(active) = modal.as_mut() else {
        return actions;
    };

    // QuickLook is rendered by preview_panel::render_quick_look_modal
    if matches!(active, ActiveModal::QuickLook(_)) {
        return actions;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        *modal = None;
        actions.push(UiAction::CloseModal);
        return actions;
    }

    let palette = snap.palette;
    let lang = snap.lang;
    let screen = ctx.screen_rect();

    // Backdrop
    egui::Area::new(Id::new("velofm_modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(140));
        });

    let mut close_now = false;

    match active {
        ActiveModal::Properties {
            entry,
            hashes,
            computing_hashes,
            dir_stats,
            computing_dir_size,
        } => {
            render_properties_modal(
                ctx,
                entry,
                hashes.as_ref(),
                *computing_hashes,
                *dir_stats,
                *computing_dir_size,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::RecycleBin {
            items,
            selected,
            filter,
            loading,
        } => {
            render_recycle_bin_modal(
                ctx,
                items,
                selected,
                filter,
                *loading,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::ConfirmDelete { paths, permanent } => {
            render_confirm_delete_modal(
                ctx,
                paths,
                *permanent,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::NewFolder { parent, name } => {
            render_prompt_modal(
                ctx,
                "velofm_modal_new_folder",
                tr(lang, "action.new_folder"),
                tr(lang, "modal.new_folder_prompt"),
                tr(lang, "modal.create"),
                name,
                palette,
                lang,
                &mut close_now,
                |submitted| {
                    actions.push(UiAction::CreateFolder {
                        parent: parent.clone(),
                        name: submitted,
                    });
                },
            );
        }
        ActiveModal::NewFile { parent, name } => {
            render_prompt_modal(
                ctx,
                "velofm_modal_new_file",
                tr(lang, "action.new_file"),
                tr(lang, "modal.new_file_prompt"),
                tr(lang, "modal.create"),
                name,
                palette,
                lang,
                &mut close_now,
                |submitted| {
                    actions.push(UiAction::CreateFile {
                        parent: parent.clone(),
                        name: submitted,
                    });
                },
            );
        }
        ActiveModal::RenameSingle { from, new_name } => {
            render_prompt_modal(
                ctx,
                "velofm_modal_rename_single",
                tr(lang, "action.rename"),
                tr(lang, "modal.rename_prompt"),
                tr(lang, "modal.confirm"),
                new_name,
                palette,
                lang,
                &mut close_now,
                |submitted| {
                    actions.push(UiAction::RenameItem {
                        from: from.clone(),
                        new_name: submitted,
                    });
                },
            );
        }
        ActiveModal::SaveWorkspace { name } => {
            render_prompt_modal(
                ctx,
                "velofm_modal_save_workspace",
                tr(lang, "sidebar.save_workspace"),
                tr(lang, "modal.workspace_prompt"),
                tr(lang, "modal.save"),
                name,
                palette,
                lang,
                &mut close_now,
                |submitted| {
                    actions.push(UiAction::SaveWorkspace(submitted));
                },
            );
        }
        ActiveModal::TransferConflict {
            conflict,
            apply_to_all,
        } => {
            render_conflict_modal(
                ctx,
                conflict,
                apply_to_all,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::Settings => {
            render_settings_modal(ctx, config, snap, &mut actions, &mut close_now);
        }
        ActiveModal::Shortcuts => {
            render_shortcuts_modal(ctx, snap, &mut close_now);
        }
        ActiveModal::QuickLook(_) => {}
    }

    if close_now {
        *modal = None;
        actions.push(UiAction::CloseModal);
    }

    actions
}

// ============================================================================
// Properties & Checksums Modal
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_properties_modal(
    ctx: &egui::Context,
    entry: &mut FileEntry,
    hashes: Option<&FileHashes>,
    computing_hashes: bool,
    dir_stats: Option<(u64, usize, usize)>,
    computing_dir_size: bool,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(format!("{} — {}", tr(lang, "action.properties"), entry.name))
        .id(Id::new("velofm_modal_properties"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(520.0, 470.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                // General info
                egui::Grid::new("velofm_props_grid")
                    .num_columns(2)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new(tr(lang, "col.name")).strong());
                        ui.label(RichText::new(&entry.name).color(palette.text_primary));
                        ui.end_row();

                        ui.label(RichText::new(tr(lang, "col.type")).strong());
                        let kind_lbl = match entry.kind {
                            EntryKind::Directory => tr(lang, "kind.folder"),
                            EntryKind::File => tr(lang, "kind.file"),
                            EntryKind::SymlinkFile | EntryKind::SymlinkDir => {
                                tr(lang, "kind.symlink")
                            }
                        };
                        ui.label(kind_lbl);
                        ui.end_row();

                        ui.label(RichText::new(tr(lang, "props.location")).strong());
                        ui.horizontal(|ui| {
                            let p = entry.path.display().to_string();
                            ui.label(RichText::new(&p).small().monospace().color(palette.text_secondary));
                            if ui.small_button(tr(lang, "action.copy")).clicked() {
                                ui.ctx().copy_text(p);
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new(tr(lang, "props.size")).strong());
                        if entry.is_dir() {
                            ui.horizontal(|ui| {
                                if computing_dir_size {
                                    ui.spinner();
                                    ui.label(l10n(lang, "Calculating...", "Hesaplanıyor..."));
                                } else if let Some((bytes, files, dirs)) = dir_stats {
                                    ui.label(format!(
                                        "{} ({bytes} B) • {files} {}, {dirs} {}",
                                        format_bytes(bytes),
                                        l10n(lang, "files", "dosya"),
                                        l10n(lang, "folders", "klasör"),
                                    ));
                                } else {
                                    ui.label("--");
                                    if ui
                                        .small_button(l10n(lang, "Calculate", "Hesapla"))
                                        .clicked()
                                    {
                                        actions.push(UiAction::ComputeDirSize(entry.path.clone()));
                                    }
                                }
                            });
                        } else {
                            ui.label(format!(
                                "{} ({} B)",
                                format_bytes(entry.size),
                                entry.size
                            ));
                        }
                        ui.end_row();

                        ui.label(RichText::new(tr(lang, "props.created")).strong());
                        ui.label(
                            entry
                                .created
                                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                                .unwrap_or_else(|| "--".to_string()),
                        );
                        ui.end_row();

                        ui.label(RichText::new(tr(lang, "props.modified")).strong());
                        ui.label(
                            entry
                                .modified
                                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                                .unwrap_or_else(|| "--".to_string()),
                        );
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.separator();

                // Windows Attributes (interactive)
                ui.label(
                    RichText::new(tr(lang, "props.attributes"))
                        .strong()
                        .color(palette.accent),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let mut ro = entry.attributes.contains(FileAttributes::READONLY);
                    let mut hid = entry.attributes.contains(FileAttributes::HIDDEN);
                    let mut sys = entry.attributes.contains(FileAttributes::SYSTEM);
                    let mut arch = entry.attributes.contains(FileAttributes::ARCHIVE);
                    let mut changed = false;

                    if ui
                        .checkbox(&mut ro, l10n(lang, "Read-Only", "Salt Okunur"))
                        .changed()
                    {
                        entry.attributes.set(FileAttributes::READONLY, ro);
                        changed = true;
                    }
                    if ui
                        .checkbox(&mut hid, l10n(lang, "Hidden", "Gizli"))
                        .changed()
                    {
                        entry.attributes.set(FileAttributes::HIDDEN, hid);
                        changed = true;
                    }
                    if ui
                        .checkbox(&mut sys, l10n(lang, "System", "Sistem"))
                        .changed()
                    {
                        entry.attributes.set(FileAttributes::SYSTEM, sys);
                        changed = true;
                    }
                    if ui
                        .checkbox(&mut arch, l10n(lang, "Archive", "Arşiv"))
                        .changed()
                    {
                        entry.attributes.set(FileAttributes::ARCHIVE, arch);
                        changed = true;
                    }

                    if changed {
                        actions.push(UiAction::SetFileAttributes {
                            path: entry.path.clone(),
                            attributes: entry.attributes,
                        });
                    }
                });

                ui.add_space(8.0);
                ui.separator();

                // Checksums
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "tool.hashes"))
                            .strong()
                            .color(palette.accent),
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if computing_hashes {
                            ui.spinner();
                        } else if !entry.is_dir()
                            && ui.button(tr(lang, "props.compute_hashes")).clicked()
                        {
                            actions.push(UiAction::ComputeHashes(entry.path.clone()));
                        }
                    });
                });
                ui.add_space(4.0);

                if let Some(h) = hashes {
                    render_hash_row(ui, "BLAKE3", &h.blake3, palette, lang);
                    render_hash_row(ui, "SHA-256", &h.sha256, palette, lang);
                    render_hash_row(ui, "CRC32", &h.crc32, palette, lang);
                } else if !entry.is_dir() && !computing_hashes {
                    ui.label(
                        RichText::new(l10n(
                            lang,
                            "Click 'Compute Checksums' to calculate BLAKE3, SHA-256, and CRC32.",
                            "BLAKE3, SHA-256 ve CRC32 hesaplamak için 'Sağlama Toplamlarını Hesapla'ya tıklayın.",
                        ))
                        .small()
                        .color(palette.text_muted),
                    );
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .button(l10n(lang, "Windows Properties...", "Windows Özellikleri..."))
                    .clicked()
                {
                    actions.push(UiAction::OpenNativeProperties(entry.path.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(tr(lang, "modal.close")).clicked() {
                        *close_now = true;
                    }
                });
            });
        });

    if !open {
        *close_now = true;
    }
}

fn render_hash_row(
    ui: &mut Ui,
    label: &str,
    digest: &str,
    palette: &ThemePalette,
    lang: Language,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{label}:")).strong().small());
        ui.label(
            RichText::new(digest)
                .small()
                .monospace()
                .color(palette.text_secondary),
        );
        if ui
            .small_button(l10n(lang, "Copy", "Kopyala"))
            .clicked()
        {
            ui.ctx().copy_text(digest.to_string());
        }
    });
}

// ============================================================================
// Confirm Delete Modal
// ============================================================================

fn render_confirm_delete_modal(
    ctx: &egui::Context,
    paths: &[PathBuf],
    permanent: bool,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(tr(lang, "modal.delete_title"))
        .id(Id::new("velofm_modal_confirm_delete"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(460.0, 290.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            let msg = if permanent {
                tr(lang, "modal.delete_perm_msg")
            } else {
                tr(lang, "modal.delete_trash_msg")
            };
            ui.label(
                RichText::new(msg)
                    .strong()
                    .color(if permanent {
                        palette.error
                    } else {
                        palette.warning
                    }),
            );
            ui.add_space(6.0);

            egui::Frame::new()
                .fill(palette.bg_primary)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .max_height(160.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for p in paths {
                                ui.label(
                                    RichText::new(p.display().to_string())
                                        .small()
                                        .monospace()
                                        .color(palette.text_primary),
                                );
                            }
                        });
                });

            let (enter_confirm, esc_cancel) = ctx.input(|i| {
                (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape))
            });

            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let confirm_label = format!(
                    "{} (Enter)",
                    if permanent {
                        tr(lang, "action.delete_perm")
                    } else {
                        tr(lang, "action.delete")
                    }
                );
                let confirm_btn = egui::Button::new(
                    RichText::new(confirm_label)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(palette.error);

                if ui.add(confirm_btn).clicked() || enter_confirm {
                    actions.push(UiAction::ConfirmDelete {
                        paths: paths.to_vec(),
                        permanent,
                    });
                    *close_now = true;
                }
                if ui.button(format!("{} (Esc)", tr(lang, "modal.cancel"))).clicked() || esc_cancel {
                    *close_now = true;
                }
            });
        });

    if !open {
        *close_now = true;
    }
}

// ============================================================================
// Single-Input Prompt Modal (NewFolder, NewFile, RenameSingle, SaveWorkspace)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_prompt_modal(
    ctx: &egui::Context,
    id_salt: &str,
    title: &str,
    prompt_label: &str,
    confirm_label: &str,
    value: &mut String,
    palette: &ThemePalette,
    lang: Language,
    close_now: &mut bool,
    on_submit: impl FnOnce(String),
) {
    let mut open = true;
    let mut submit = false;

    egui::Window::new(title)
        .id(Id::new(id_salt))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(400.0, 140.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.label(RichText::new(prompt_label).color(palette.text_secondary));
            ui.add_space(4.0);
            let resp = ui.add(
                egui::TextEdit::singleline(value)
                    .id(Id::new((id_salt, "input")))
                    .desired_width(f32::INFINITY),
            );
            resp.request_focus();
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }

            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let valid = !value.trim().is_empty();
                if ui
                    .add_enabled(
                        valid,
                        egui::Button::new(
                            RichText::new(confirm_label)
                                .strong()
                                .color(palette.accent),
                        ),
                    )
                    .clicked()
                {
                    submit = true;
                }
                if ui.button(tr(lang, "modal.cancel")).clicked() {
                    *close_now = true;
                }
            });
        });

    if submit && !value.trim().is_empty() {
        on_submit(value.trim().to_string());
        *close_now = true;
    } else if !open {
        *close_now = true;
    }
}

// ============================================================================
// Transfer Conflict Modal & Floating Transfer Queue
// ============================================================================

fn render_conflict_modal(
    ctx: &egui::Context,
    conflict: &TransferConflict,
    apply_to_all: &mut bool,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(tr(lang, "conflict.title"))
        .id(Id::new("velofm_modal_conflict"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(520.0, 290.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.label(RichText::new(tr(lang, "conflict.message")).strong().color(palette.warning));
            ui.add_space(6.0);

            egui::Frame::new()
                .fill(palette.bg_secondary)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            l10n(lang, "Source", "Kaynak"),
                            conflict.source_path.display()
                        ))
                        .small()
                        .monospace(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "  {} • {}",
                            format_bytes(conflict.source_size),
                            conflict
                                .source_modified
                                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                                .unwrap_or_else(|| "--".to_string())
                        ))
                        .small()
                        .color(palette.text_secondary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            l10n(lang, "Destination", "Hedef"),
                            conflict.dest_path.display()
                        ))
                        .small()
                        .monospace(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "  {} • {}",
                            format_bytes(conflict.dest_size),
                            conflict
                                .dest_modified
                                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                                .unwrap_or_else(|| "--".to_string())
                        ))
                        .small()
                        .color(palette.text_secondary),
                    );
                });

            ui.add_space(8.0);
            ui.checkbox(apply_to_all, tr(lang, "conflict.apply_all"));
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(
                        RichText::new(tr(lang, "conflict.overwrite"))
                            .strong()
                            .color(palette.warning),
                    )
                    .clicked()
                {
                    actions.push(UiAction::ResolveConflict {
                        conflict_id: conflict.conflict_id,
                        action: ConflictAction::Overwrite,
                        apply_to_all: *apply_to_all,
                    });
                    *close_now = true;
                }
                if ui.button(tr(lang, "conflict.skip")).clicked() {
                    actions.push(UiAction::ResolveConflict {
                        conflict_id: conflict.conflict_id,
                        action: ConflictAction::Skip,
                        apply_to_all: *apply_to_all,
                    });
                    *close_now = true;
                }
                if ui.button(tr(lang, "conflict.rename_auto")).clicked() {
                    actions.push(UiAction::ResolveConflict {
                        conflict_id: conflict.conflict_id,
                        action: ConflictAction::RenameAuto,
                        apply_to_all: *apply_to_all,
                    });
                    *close_now = true;
                }
                if ui
                    .button(l10n(lang, "Overwrite if Newer", "Yeniyse Üzerine Yaz"))
                    .clicked()
                {
                    let action = match (conflict.source_modified, conflict.dest_modified) {
                        (Some(src), Some(dst)) if src > dst => ConflictAction::Overwrite,
                        _ => ConflictAction::Skip,
                    };
                    actions.push(UiAction::ResolveConflict {
                        conflict_id: conflict.conflict_id,
                        action,
                        apply_to_all: *apply_to_all,
                    });
                    *close_now = true;
                }
                if ui
                    .button(RichText::new(tr(lang, "modal.cancel")).color(palette.error))
                    .clicked()
                {
                    actions.push(UiAction::ResolveConflict {
                        conflict_id: conflict.conflict_id,
                        action: ConflictAction::Cancel,
                        apply_to_all: *apply_to_all,
                    });
                    *close_now = true;
                }
            });
        });

    if !open {
        actions.push(UiAction::ResolveConflict {
            conflict_id: conflict.conflict_id,
            action: ConflictAction::Cancel,
            apply_to_all: false,
        });
        *close_now = true;
    }
}

fn render_transfer_queue(
    ctx: &egui::Context,
    transfers: &[TransferJob],
    force_show: bool,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let collapsed_id = Id::new("velofm_transfer_queue_collapsed");
    let mut collapsed = ctx
        .data(|d| d.get_temp::<bool>(collapsed_id))
        .unwrap_or(false);

    let active_count = transfers
        .iter()
        .filter(|j| {
            matches!(
                j.state,
                TransferState::Queued
                    | TransferState::Running
                    | TransferState::Paused
                    | TransferState::WaitingConflict
            )
        })
        .count();

    if !force_show && active_count == 0 && collapsed {
        return;
    }

    let mut open = true;
    egui::Window::new(format!("{} ({active_count})", tr(lang, "transfer.queue")))
        .id(Id::new("velofm_transfer_queue_window"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-14.0, -34.0))
        .resizable(false)
        .collapsible(true)
        .open(&mut open)
        .default_width(360.0)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{active_count} {} / {} {}",
                        l10n(lang, "active", "etkin"),
                        transfers.len(),
                        l10n(lang, "total", "toplam")
                    ))
                    .small()
                    .color(palette.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button(if collapsed { "+" } else { "–" })
                        .clicked()
                    {
                        collapsed = !collapsed;
                        ctx.data_mut(|d| d.insert_temp(collapsed_id, collapsed));
                    }
                });
            });

            if collapsed {
                return;
            }
            if transfers.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr(lang, "transfer.idle"))
                        .small()
                        .color(palette.text_muted),
                );
                return;
            }

            ScrollArea::vertical()
                .max_height(240.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for job in transfers.iter().rev().take(12) {
                        let kind_lbl = match job.kind {
                            TransferKind::Copy => tr(lang, "action.copy"),
                            TransferKind::Move => l10n(lang, "Move", "Taşı"),
                            TransferKind::Delete => tr(lang, "action.delete"),
                            TransferKind::Extract => tr(lang, "archive.extract_all"),
                        };
                        let progress = if job.bytes_total > 0 {
                            (job.bytes_done as f32 / job.bytes_total as f32).clamp(0.0, 1.0)
                        } else if job.items_total > 0 {
                            (job.items_done as f32 / job.items_total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };

                        egui::Frame::new()
                            .fill(palette.bg_secondary)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(kind_lbl).strong().small());
                                    ui.label(
                                        RichText::new(&job.current_item)
                                            .small()
                                            .color(palette.text_secondary),
                                    );
                                });
                                ui.add(
                                    egui::ProgressBar::new(progress)
                                        .show_percentage()
                                        .fill(match job.state {
                                            TransferState::Failed => palette.error,
                                            TransferState::Completed => palette.success,
                                            TransferState::Paused => palette.warning,
                                            _ => palette.accent,
                                        }),
                                );
                                ui.horizontal(|ui| {
                                    let speed_mb = job.bytes_per_sec / (1024.0 * 1024.0);
                                    let eta = job
                                        .eta_seconds
                                        .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                                        .unwrap_or_else(|| "--:--".to_string());
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {} • {speed_mb:.1} MB/s • ETA {eta}",
                                            format_bytes(job.bytes_done),
                                            format_bytes(job.bytes_total)
                                        ))
                                        .small()
                                        .color(palette.text_muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if matches!(
                                                job.state,
                                                TransferState::Running
                                                    | TransferState::Paused
                                                    | TransferState::Queued
                                            ) {
                                                if ui
                                                    .small_button(tr(lang, "transfer.cancel"))
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::CancelTransfer(job.id));
                                                }
                                                if job.state == TransferState::Paused {
                                                    if ui
                                                        .small_button(tr(lang, "transfer.resume"))
                                                        .clicked()
                                                    {
                                                        actions.push(UiAction::ResumeTransfer(job.id));
                                                    }
                                                } else if ui
                                                    .small_button(tr(lang, "transfer.pause"))
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::PauseTransfer(job.id));
                                                }
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(4.0);
                    }
                });
        });

    if !open {
        if let Ok(mut shared) = crate::ui::shared_state(ctx).lock() {
            shared.show_transfer_popup = false;
        }
        ctx.data_mut(|d| d.insert_temp(collapsed_id, true));
    }
}

// ============================================================================
// Settings & Keyboard Shortcuts Modal
// ============================================================================

fn render_settings_modal(
    ctx: &egui::Context,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let tab_id = Id::new("velofm_settings_active_tab");
    let mut active_tab = ctx
        .data(|d| d.get_temp::<SettingsTab>(tab_id))
        .unwrap_or(SettingsTab::Appearance);

    let mut open = true;
    egui::Window::new(tr(lang, "settings.title"))
        .id(Id::new("velofm_modal_settings"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(620.0, 500.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut active_tab,
                    SettingsTab::Appearance,
                    l10n(lang, "Appearance & Behavior", "Görünüm ve Davranış"),
                );
                ui.selectable_value(
                    &mut active_tab,
                    SettingsTab::System,
                    l10n(lang, "Windows Integration", "Windows Entegrasyonu"),
                );
                ui.selectable_value(
                    &mut active_tab,
                    SettingsTab::Shortcuts,
                    tr(lang, "action.shortcuts"),
                );
                ui.selectable_value(
                    &mut active_tab,
                    SettingsTab::About,
                    l10n(lang, "About VeloFM", "VeloFM Hakkında"),
                );
            });
            ui.separator();
            ctx.data_mut(|d| d.insert_temp(tab_id, active_tab));

            ScrollArea::vertical()
                .max_height(390.0)
                .auto_shrink([false, false])
                .show(ui, |ui| match active_tab {
                    SettingsTab::Appearance => {
                        render_settings_appearance(ui, config, snap, actions);
                    }
                    SettingsTab::System => {
                        render_settings_system(ctx, ui, snap, actions);
                    }
                    SettingsTab::Shortcuts => {
                        render_shortcuts_content(ui, snap);
                    }
                    SettingsTab::About => {
                        render_about_content(ui, snap);
                    }
                });

            ui.add_space(6.0);
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(lang, "modal.close")).clicked() {
                    *close_now = true;
                }
            });
        });

    if !open {
        *close_now = true;
    }
}

fn render_settings_appearance(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    // Theme Picker with swatches
    ui.label(RichText::new(tr(lang, "theme.label")).strong().color(palette.accent));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for theme in ThemeKind::ALL {
            let p = ThemePalette::from_theme(theme);
            let selected = snap.theme == theme;
            let resp = egui::Frame::new()
                .fill(p.bg_primary)
                .stroke(Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected { p.accent } else { p.border },
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (swatch, _) =
                            ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                        ui.painter().rect_filled(swatch, 3.0, p.accent);
                        ui.label(RichText::new(tr(lang, theme.i18n_key())).color(p.text_primary));
                    });
                })
                .response
                .interact(egui::Sense::click());
            if resp.clicked() {
                actions.push(UiAction::SetTheme(theme));
            }
        }
    });

    ui.add_space(10.0);

    // Density Picker
    ui.label(RichText::new(tr(lang, "density.label")).strong().color(palette.accent));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for density in UiDensity::ALL {
            let label = format!(
                "{} ({:.1}px)",
                tr(lang, density.i18n_key()),
                density.font_size()
            );
            if ui.selectable_label(snap.density == density, label).clicked() {
                actions.push(UiAction::SetDensity(density));
            }
        }
    });

    ui.add_space(10.0);

    // Language Picker
    ui.label(RichText::new(tr(lang, "lang.label")).strong().color(palette.accent));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for l in [Language::En, Language::Tr] {
            if ui
                .selectable_label(snap.lang == l, l.display_name())
                .clicked()
            {
                actions.push(UiAction::SetLanguage(l));
            }
        }
    });

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(6.0);

    // Behavior Toggles
    let mut folders_first = config.folders_first;
    if ui
        .checkbox(&mut folders_first, tr(lang, "settings.folders_first"))
        .changed()
    {
        actions.push(UiAction::ToggleFoldersFirst);
    }

    let mut show_hidden = snap.show_hidden;
    if ui
        .checkbox(&mut show_hidden, tr(lang, "settings.show_hidden"))
        .changed()
    {
        actions.push(UiAction::ToggleHidden);
    }

    let mut show_extensions = snap.show_extensions;
    if ui
        .checkbox(&mut show_extensions, tr(lang, "settings.show_extensions"))
        .changed()
    {
        actions.push(UiAction::ToggleExtensions);
    }

    let mut confirm_delete = config.confirm_delete;
    if ui
        .checkbox(&mut confirm_delete, tr(lang, "settings.confirm_delete"))
        .changed()
    {
        actions.push(UiAction::SetConfirmDelete(confirm_delete));
    }
}

fn render_shortcuts_modal(
    ctx: &egui::Context,
    snap: &UiContextSnapshot<'_>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(tr(lang, "action.shortcuts"))
        .id(Id::new("velofm_modal_shortcuts"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(620.0, 480.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .max_height(400.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    render_shortcuts_content(ui, snap);
                });
            ui.add_space(6.0);
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(lang, "modal.close")).clicked() {
                    *close_now = true;
                }
            });
        });

    if !open {
        *close_now = true;
    }
}

fn render_shortcuts_content(ui: &mut Ui, snap: &UiContextSnapshot<'_>) {
    let palette = snap.palette;
    let lang = snap.lang;

    let sections: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            l10n(lang, "Global & Search", "Genel ve Arama"),
            vec![
                ("Ctrl+P / Ctrl+Shift+P", tr(lang, "action.command_palette")),
                ("Ctrl+F", l10n(lang, "Focus inline filter", "Satır içi filtreye odaklan")),
                ("Ctrl+Shift+F", tr(lang, "tool.search")),
                ("Ctrl+,", tr(lang, "action.settings")),
                ("F1", tr(lang, "action.shortcuts")),
            ],
        ),
        (
            l10n(lang, "Views & Panes", "Görünümler ve Paneller"),
            vec![
                ("Space", tr(lang, "action.quick_look")),
                ("Alt+P", tr(lang, "action.preview")),
                ("F3 / Ctrl+\\", tr(lang, "action.dual_pane")),
                ("Tab / F6", l10n(lang, "Switch active pane", "Etkin paneli değiştir")),
                ("Ctrl+1 / 2 / 3", l10n(lang, "Details / Grid / Compact", "Ayrıntılar / Izgara / Kompakt")),
                ("Ctrl+H", tr(lang, "action.hidden_files")),
            ],
        ),
        (
            l10n(lang, "Navigation & Tabs", "Gezinme ve Sekmeler"),
            vec![
                ("Ctrl+T / Ctrl+W", l10n(lang, "New / Close tab", "Yeni / Sekmeyi kapat")),
                ("Ctrl+Tab", l10n(lang, "Next / Previous tab", "Sonraki / Önceki sekme")),
                ("Alt+Left / Backspace", tr(lang, "nav.back")),
                ("Alt+Right", tr(lang, "nav.forward")),
                ("Alt+Up", tr(lang, "nav.up")),
                ("Ctrl+L / Alt+D", l10n(lang, "Edit path bar", "Adres çubuğunu düzenle")),
                ("Ctrl+R", tr(lang, "nav.refresh")),
            ],
        ),
        (
            l10n(lang, "File Operations & Tools", "Dosya İşlemleri ve Araçlar"),
            vec![
                ("Ctrl+C / Ctrl+X / Ctrl+V", l10n(lang, "Copy / Cut / Paste", "Kopyala / Kes / Yapıştır")),
                ("F5 / Shift+F6", l10n(lang, "Copy / Move to other pane", "Diğer panele kopyala / taşı")),
                ("F2", tr(lang, "action.rename")),
                ("Delete / Shift+Delete", l10n(lang, "Trash / Permanent delete", "Çöp kutusu / Kalıcı sil")),
                ("Ctrl+Shift+N / Ctrl+Alt+N", l10n(lang, "New Folder / New File", "Yeni Klasör / Yeni Dosya")),
                ("Ctrl+Z / Ctrl+Y", l10n(lang, "Undo / Redo", "Geri Al / Yinele")),
                ("Alt+Enter", tr(lang, "action.properties")),
                ("Ctrl+M", tr(lang, "tool.batch_rename")),
                ("Ctrl+D", tr(lang, "tool.dir_diff")),
                ("Ctrl+`", tr(lang, "action.open_terminal")),
            ],
        ),
    ];

    for (heading, rows) in sections {
        ui.label(RichText::new(heading).strong().color(palette.accent));
        ui.add_space(3.0);
        egui::Grid::new(("velofm_shortcuts_grid", heading))
            .num_columns(2)
            .striped(true)
            .spacing([18.0, 4.0])
            .show(ui, |ui| {
                for (keys, desc) in rows {
                    egui::Frame::new()
                        .fill(palette.bg_secondary)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(keys).small().monospace().color(palette.info));
                        });
                    ui.label(RichText::new(desc).color(palette.text_primary));
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
    }
}

fn render_settings_system(
    ctx: &egui::Context,
    ui: &mut Ui,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let cache_id = Id::new("velofm_sys_status_cache");
    let status = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(cache_id, crate::platform::default_handler::query_status)
            .clone()
    });

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(l10n(
                lang,
                "Default Windows File Manager",
                "Varsayılan Windows Dosya Gezgini",
            ))
            .strong()
            .color(palette.accent),
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if ui
                .small_button(l10n(lang, "Refresh Status", "Durumu Yenile"))
                .clicked()
            {
                let fresh = crate::platform::default_handler::query_status();
                ctx.data_mut(|d| d.insert_temp(cache_id, fresh));
            }
        });
    });
    ui.add_space(4.0);

    egui::Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(l10n(lang, "Current Handler:", "Aktif Gezgin:"))
                        .strong()
                        .color(palette.text_primary),
                );
                let (badge, col) = if status.is_default_explorer {
                    (
                        l10n(lang, "VeloFM (Default)", "VeloFM (Varsayılan)"),
                        palette.success,
                    )
                } else {
                    (
                        l10n(lang, "Windows File Explorer", "Windows Dosya Gezgini"),
                        palette.text_secondary,
                    )
                };
                ui.label(RichText::new(badge).strong().color(col));
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new(l10n(
                    lang,
                    "Installs a per-user (HKCU) shell override so Win+E, folders, drives, and 'Show in Folder' open VeloFM. Virtual Windows panels (Control Panel, Network) safely forward to explorer.exe. Fully reversible in 1 click without admin privileges.",
                    "Kullanıcı bazlı (HKCU) kayıt defteri yönlendirmesiyle Win+E, klasörler, sürücüler ve 'Klasörde Göster' işlemlerinde VeloFM açılır. Denetim Masası ve Ağ gibi sanal sistem ekranları otomatik olarak explorer.exe'ye aktarılır. Yönetici izni gerekmez ve tek tıkla geri alınabilir.",
                ))
                .small()
                .color(palette.text_secondary),
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if !status.is_default_explorer {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(l10n(
                                    lang,
                                    "Set VeloFM as Default File Explorer",
                                    "VeloFM'i Varsayılan Dosya Gezgini Yap",
                                ))
                                .strong()
                                .color(Color32::WHITE),
                            )
                            .fill(palette.accent),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::InstallDefaultFileManager);
                    }
                } else if ui
                    .button(l10n(
                        lang,
                        "Restore Windows File Explorer",
                        "Windows Dosya Gezgini'ne Geri Dön",
                    ))
                    .clicked()
                {
                    actions.push(UiAction::UninstallDefaultFileManager);
                }
            });
        });

    ui.add_space(10.0);

    egui::Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                RichText::new(l10n(
                    lang,
                    "Context Menu & App Installation",
                    "Sağ Tık Menüsü ve Kurulum",
                ))
                .strong()
                .color(palette.accent),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let ctx_lbl = if status.has_context_menu {
                    l10n(
                        lang,
                        "Remove 'Open in VeloFM' from Context Menu",
                        "Sağ Tık Menüsünden 'VeloFM ile Aç'ı Kaldır",
                    )
                } else {
                    l10n(
                        lang,
                        "Add 'Open in VeloFM' to Context Menu",
                        "Sağ Tık Menüsüne 'VeloFM ile Aç' Ekle",
                    )
                };
                if ui.button(ctx_lbl).clicked() {
                    actions.push(UiAction::ToggleContextMenu(!status.has_context_menu));
                }

                if ui
                    .button(l10n(
                        lang,
                        "Create Start Menu Shortcut",
                        "Başlat Menüsü Kısayolu Oluştur",
                    ))
                    .clicked()
                {
                    actions.push(UiAction::CreateStartMenuShortcut);
                }
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{}: {} ({})",
                    l10n(lang, "Installed Binary", "Kurulu Program"),
                    status.installed_exe.display(),
                    if status.is_installed_binary_present {
                        l10n(lang, "Ready", "Hazır")
                    } else {
                        l10n(lang, "Not copied yet", "Henüz kopyalanmadı")
                    }
                ))
                .small()
                .monospace()
                .color(palette.text_muted),
            );
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    l10n(lang, "Start Menu Shortcut", "Başlat Menüsü Kısayolu"),
                    if status.has_start_menu_shortcut {
                        l10n(lang, "Present", "Mevcut")
                    } else {
                        l10n(lang, "Not created", "Oluşturulmadı")
                    }
                ))
                .small()
                .monospace()
                .color(palette.text_muted),
            );
        });
}

fn render_about_content(ui: &mut Ui, snap: &UiContextSnapshot<'_>) {
    let palette = snap.palette;
    let lang = snap.lang;

    ui.label(
        RichText::new("VeloFM v0.1.0")
            .size(snap.density.font_size() + 4.0)
            .strong()
            .color(palette.accent),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(l10n(
            lang,
            "Ultra-fast native Rust Windows File Explorer with dual-pane browsing, virtualized views, squarified disk treemap, BLAKE3 duplicate finder, batch rename studio, and built-in ZIP & PowerShell integration.",
            "Çift panel gezinme, sanallaştırılmış görünümler, disk treemap, BLAKE3 yinelenen dosya bulucu, toplu yeniden adlandırma stüdyosu, ZIP yöneticisi ve PowerShell entegrasyonu sunan ultra hızlı yerel Rust Windows Dosya Gezgini.",
        ))
        .color(palette.text_primary),
    );
    ui.add_space(8.0);
    let mem_line = crate::platform::windows_api::current_process_memory_mb()
        .map(|mb| format!("{}: {mb:.1} MB", l10n(lang, "Process RSS Memory", "İşlem Bellek Kullanımı")))
        .unwrap_or_default();
    if !mem_line.is_empty() {
        ui.label(
            RichText::new(mem_line)
                .small()
                .monospace()
                .color(palette.success),
        );
        ui.add_space(4.0);
    }
    ui.label(
        RichText::new("Engine: eframe / egui 0.31 • rayon • blake3 • syntect • nucleo-matcher")
            .small()
            .monospace()
            .color(palette.text_muted),
    );
}

// ============================================================================
// Recycle Bin Browser Modal
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_recycle_bin_modal(
    ctx: &egui::Context,
    items: &[RecycleItem],
    selected: &mut HashSet<PathBuf>,
    filter: &mut String,
    loading: bool,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(l10n(lang, "Recycle Bin", "Geri Dönüşüm Kutusu"))
        .id(Id::new("velofm_modal_recycle_bin"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(660.0, 480.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(filter)
                        .desired_width(240.0)
                        .hint_text(l10n(lang, "Filter deleted items...", "Silinen öğeleri filtrele...")),
                );
                if ui.button(tr(lang, "nav.refresh")).clicked() {
                    actions.push(UiAction::RefreshRecycleBin);
                }
                if loading {
                    ui.spinner();
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(RichText::new(l10n(lang, "Empty Recycle Bin", "Kutuyu Boşalt")).color(palette.error))
                        .clicked()
                    {
                        actions.push(UiAction::EmptyRecycleBin);
                    }
                    if ui
                        .add_enabled(
                            !selected.is_empty(),
                            egui::Button::new(l10n(lang, "Restore Selected", "Seçilenleri Geri Yükle")),
                        )
                        .clicked()
                    {
                        let paths: Vec<PathBuf> = selected.drain().collect();
                        actions.push(UiAction::RestoreRecycleItems(paths));
                    }
                });
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.small_button(tr(lang, "action.select_all")).clicked() {
                    for it in items {
                        selected.insert(it.original_path.clone());
                    }
                }
                if ui
                    .small_button(l10n(lang, "Clear", "Temizle"))
                    .clicked()
                {
                    selected.clear();
                }
                ui.label(
                    RichText::new(format!(
                        "{} {} • {} {}",
                        items.len(),
                        tr(lang, "status.items"),
                        selected.len(),
                        tr(lang, "status.selected")
                    ))
                    .small()
                    .color(palette.text_secondary),
                );
            });

            ui.separator();

            let needle = filter.trim().to_ascii_lowercase();
            let filtered: Vec<&RecycleItem> = items
                .iter()
                .filter(|it| {
                    needle.is_empty()
                        || it
                            .original_path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(&needle)
                })
                .collect();

            if filtered.is_empty() && !loading {
                ui.add_space(24.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new(l10n(
                            lang,
                            "Recycle Bin is empty.",
                            "Geri Dönüşüm Kutusu boş.",
                        ))
                        .color(palette.text_muted),
                    );
                });
            } else {
                ScrollArea::vertical()
                    .max_height(330.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for item in filtered {
                            let mut checked = selected.contains(&item.original_path);
                            let name = item
                                .original_path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| item.original_path.display().to_string());
                            let parent = item
                                .original_path
                                .parent()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut checked, "").changed() {
                                    if checked {
                                        selected.insert(item.original_path.clone());
                                    } else {
                                        selected.remove(&item.original_path);
                                    }
                                }
                                ui.label(RichText::new(name).strong().color(palette.text_primary));
                                ui.label(
                                    RichText::new(parent)
                                        .small()
                                        .monospace()
                                        .color(palette.text_muted),
                                );
                            });
                        }
                    });
            }

            ui.add_space(6.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .button(l10n(lang, "Open in Windows Explorer", "Windows Gezgini'nde Aç"))
                    .clicked()
                {
                    let _ = crate::platform::windows_api::shell_open(std::path::Path::new(
                        "shell:RecycleBinFolder",
                    ));
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(tr(lang, "modal.close")).clicked() {
                        *close_now = true;
                    }
                });
            });
        });

    if !open {
        *close_now = true;
    }
}

fn modal_frame(ctx: &egui::Context, palette: &ThemePalette) -> egui::Frame {
    egui::Frame::window(&ctx.style())
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.5_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
}
