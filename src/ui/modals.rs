use crate::model::{
    config_path, format_bytes, shortcuts_registry, tr, tr_fmt, AggregateProperties, AppConfig,
    AutoFolderSizeMode, BackspaceAction, ClickMode, ConflictAction, ConflictPolicy, DateFormat,
    DetailsColumn, DragDropPolicy, EntryKind, FileAttributes, FileEntry, FileHashes, Language,
    RecycleItem,
    SettingsSection, ShortcutCategory, SortColumn, SortDirection, StartupMode,
    SystemIntegrationStatus, TagColor, TerminalApp, ThemeKind, TransferConflict, TransferJob,
    TransferState, UiDensity, UndoAction, UpdateState, ViewMode,
};
use crate::tools::preview::{available_syntax_themes, is_syntax_assets_ready, warm_syntax_assets};
use crate::ui::theme::ThemePalette;
use crate::ui::{shared_state, ActiveModal, UiAction, UiContextSnapshot};
use chrono::{DateTime, Local, Utc};
use egui::{
    Align, Color32, CornerRadius, Id, Key, Margin, RichText, ScrollArea, Stroke, Ui, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

const UNDO_REDO_SNAPSHOT_ID: &str = "velofm_undo_redo_snapshot";

const ACCENT_PRESETS: [([u8; 3], &str); 7] = [
    ([0x4C, 0x8D, 0xFF], "#4C8DFF"),
    ([0x7C, 0x6C, 0xFF], "#7C6CFF"),
    ([0x3F, 0xB9, 0x50], "#3FB950"),
    ([0xD2, 0x99, 0x22], "#D29922"),
    ([0xF8, 0x51, 0x49], "#F85149"),
    ([0x39, 0xC5, 0xCF], "#39C5CF"),
    ([0xCB, 0xA6, 0xF7], "#CBA6F7"),
];

const FALLBACK_SYNTAX_THEMES: &[&str] = &[
    "base16-ocean.dark",
    "base16-eighties.dark",
    "base16-mocha.dark",
    "base16-ocean.light",
    "InspiredGitHub",
    "Solarized (dark)",
    "Solarized (light)",
];

static CACHED_SYNTAX_THEMES: OnceLock<Vec<String>> = OnceLock::new();

/// Publishes the current Undo/Redo stacks to `egui` context memory so `ActiveModal::UndoHistory`
/// can display recent reversible operations without changing `render_modals`' signature.
pub fn publish_undo_history(
    ctx: &egui::Context,
    undo_stack: &[UndoAction],
    redo_stack: &[UndoAction],
) {
    let id = Id::new(UNDO_REDO_SNAPSHOT_ID);
    ctx.data_mut(|d| {
        d.insert_temp(id, (undo_stack.to_vec(), redo_stack.to_vec()));
    });
}

/// Computes a WCAG-safe foreground color (`#111318` or `WHITE`) against `bg`.
fn contrast_fg(bg: Color32) -> Color32 {
    let lum = 0.2126 * (bg.r() as f32 / 255.0).powf(2.2)
        + 0.7152 * (bg.g() as f32 / 255.0).powf(2.2)
        + 0.0722 * (bg.b() as f32 / 255.0).powf(2.2);
    if lum > 0.36 {
        Color32::from_rgb(0x11, 0x13, 0x18)
    } else {
        Color32::WHITE
    }
}

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn format_local_datetime(dt: Option<DateTime<Utc>>) -> String {
    dt.map(|d| {
        d.with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string()
    })
    .unwrap_or_else(|| "--".to_string())
}

fn modal_frame(ctx: &egui::Context, palette: &ThemePalette) -> egui::Frame {
    egui::Frame::window(&ctx.style())
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.5_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
}

fn card_frame(palette: &ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
}

fn subcard_frame(palette: &ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.bg_secondary)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
}

fn primary_button(label: impl Into<String>, bg: Color32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.into())
            .strong()
            .color(contrast_fg(bg)),
    )
    .fill(bg)
}

/// Renders active modal dialogs (`Properties`, `PropertiesMulti`, `ConfirmDelete`, `NewFolder`,
/// `NewFile`, `RenameSingle`, `CreateArchive`, `SaveWorkspace`, `TransferConflict`, `UndoHistory`,
/// `Settings`, `ConfirmResetSettings`, `Shortcuts`, `RecycleBin`) and the authoritative floating
/// Transfer Queue window when transfers are present or toggled from the status bar.
pub fn render_modals(
    ctx: &egui::Context,
    modal: &mut Option<ActiveModal>,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    let (show_popup, transfer_errors, pending_conflicts_len) = shared_state(ctx)
        .lock()
        .map(|s| {
            (
                s.show_transfer_popup,
                s.transfer_errors.clone(),
                s.pending_conflicts.len(),
            )
        })
        .unwrap_or_else(|_| (false, HashMap::new(), 0));

    if show_popup || !snap.transfers.is_empty() {
        render_transfer_queue(
            ctx,
            snap.transfers,
            &transfer_errors,
            show_popup,
            snap,
            &mut actions,
        );
    }

    let Some(active) = modal.as_mut() else {
        return actions;
    };

    if matches!(active, ActiveModal::QuickLook(_)) {
        return actions;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        if let ActiveModal::TransferConflict { conflict, .. } = active {
            actions.push(UiAction::ResolveConflict {
                conflict_id: conflict.conflict_id,
                action: ConflictAction::Cancel,
                apply_to_all: false,
            });
        }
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
            symlink_target,
            verify_hash_input,
            rename_input,
            attributes_error,
        } => {
            render_properties_modal(
                ctx,
                entry,
                hashes.as_deref(),
                *computing_hashes,
                *dir_stats,
                *computing_dir_size,
                symlink_target.as_ref(),
                verify_hash_input,
                rename_input,
                attributes_error,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::PropertiesMulti(agg) => {
            render_properties_multi_modal(ctx, agg, snap, &mut actions, &mut close_now);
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
            let parent_lbl = parent.display().to_string();
            render_prompt_modal(
                ctx,
                "velofm_modal_new_folder",
                tr(lang, "action.new_folder"),
                tr(lang, "modal.new_folder_prompt"),
                Some(&parent_lbl),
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
            let parent_lbl = parent.display().to_string();
            render_prompt_modal(
                ctx,
                "velofm_modal_new_file",
                tr(lang, "action.new_file"),
                tr(lang, "modal.new_file_prompt"),
                Some(&parent_lbl),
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
            let from_lbl = from.display().to_string();
            render_prompt_modal(
                ctx,
                "velofm_modal_rename_single",
                tr(lang, "action.rename"),
                tr(lang, "modal.rename_prompt"),
                Some(&from_lbl),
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
        ActiveModal::CreateArchive {
            sources,
            dest_dir,
            filename,
        } => {
            render_create_archive_modal(
                ctx,
                sources,
                dest_dir,
                filename,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::SaveWorkspace { name } => {
            render_prompt_modal(
                ctx,
                "velofm_modal_save_workspace",
                tr(lang, "sidebar.save_workspace"),
                tr(lang, "modal.workspace_prompt"),
                None,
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
                pending_conflicts_len,
                snap,
                &mut actions,
                &mut close_now,
            );
        }
        ActiveModal::UndoHistory => {
            render_undo_history_modal(ctx, snap, &mut actions, &mut close_now);
        }
        ActiveModal::Settings => {
            render_settings_modal(ctx, config, snap, &mut actions, &mut close_now);
        }
        ActiveModal::ConfirmResetSettings => {
            render_confirm_reset_settings_modal(ctx, snap, &mut actions, &mut close_now);
        }
        ActiveModal::Shortcuts => {
            render_shortcuts_modal(ctx, snap, &mut close_now);
        }
        ActiveModal::UpdateDialog => {
            render_update_modal(ctx, snap, &mut actions, &mut close_now);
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
// Properties 2.0 (Single & Multi-Select Aggregate)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_properties_modal(
    ctx: &egui::Context,
    entry: &mut FileEntry,
    hashes: Option<&FileHashes>,
    computing_hashes: bool,
    dir_stats: Option<(u64, usize, usize)>,
    computing_dir_size: bool,
    symlink_target: Option<&PathBuf>,
    verify_hash_input: &mut String,
    rename_input: &mut String,
    attributes_error: &mut Option<String>,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let screen = ctx.screen_rect();
    let win_size = Vec2::new(
        560.0_f32.min((screen.width() - 32.0).max(360.0)),
        580.0_f32.min((screen.height() - 32.0).max(360.0)),
    );
    let mut open = true;

    if rename_input.is_empty() && !entry.name.is_empty() {
        *rename_input = entry.name.clone();
    }

    egui::Window::new(format!("{} — {}", tr(lang, "action.properties"), entry.name))
        .id(Id::new("velofm_modal_properties"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .default_size(win_size)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .max_height((win_size.y - 84.0).max(220.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Rename + Summary Card
                    subcard_frame(palette).show(ui, |ui| {
                        egui::Grid::new("velofm_props_grid")
                            .num_columns(2)
                            .spacing([14.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new(tr(lang, "col.name")).strong());
                                ui.horizontal(|ui| {
                                    let edit_resp = ui.add(
                                        egui::TextEdit::singleline(rename_input)
                                            .desired_width(250.0),
                                    );
                                    let trimmed = rename_input.trim();
                                    let can_rename = !trimmed.is_empty() && trimmed != entry.name;
                                    let btn_resp = ui.add_enabled(
                                        can_rename,
                                        primary_button(tr(lang, "action.rename"), palette.accent),
                                    );
                                    let submit_rename = can_rename
                                        && (btn_resp.clicked()
                                            || (edit_resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(Key::Enter))));
                                    if submit_rename {
                                        actions.push(UiAction::RenameItem {
                                            from: entry.path.clone(),
                                            new_name: trimmed.to_string(),
                                        });
                                    }
                                });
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

                                if let Some(target) = symlink_target {
                                    ui.label(
                                        RichText::new(tr(lang, "props.symlink_target")).strong(),
                                    );
                                    ui.horizontal(|ui| {
                                        let t = target.display().to_string();
                                        ui.label(
                                            RichText::new(&t)
                                                .small()
                                                .monospace()
                                                .color(palette.info),
                                        );
                                        if ui.small_button(tr(lang, "action.copy")).clicked() {
                                            ui.ctx().copy_text(t);
                                        }
                                    });
                                    ui.end_row();
                                }

                                ui.label(RichText::new(tr(lang, "props.location")).strong());
                                ui.horizontal(|ui| {
                                    let p = entry.path.display().to_string();
                                    ui.label(
                                        RichText::new(&p)
                                            .small()
                                            .monospace()
                                            .color(palette.text_secondary),
                                    );
                                    if ui.small_button(tr(lang, "action.copy_path")).clicked() {
                                        ui.ctx().copy_text(p);
                                        actions.push(UiAction::CopyPathText(vec![
                                            entry.path.clone(),
                                        ]));
                                    }
                                });
                                ui.end_row();

                                ui.label(RichText::new(tr(lang, "props.size")).strong());
                                if entry.is_dir() {
                                    ui.horizontal(|ui| {
                                        if computing_dir_size {
                                            ui.spinner();
                                        } else if let Some((bytes, files, dirs)) = dir_stats {
                                            let files_s = files.to_string();
                                            let dirs_s = dirs.to_string();
                                            let counts = tr_fmt(
                                                lang,
                                                "props.files_dirs_count",
                                                &[("files", &files_s), ("dirs", &dirs_s)],
                                            );
                                            ui.label(format!(
                                                "{} ({bytes} B) • {counts}",
                                                format_bytes(bytes),
                                            ));
                                        } else {
                                            ui.label("--");
                                            if ui
                                                .small_button(tr(
                                                    lang,
                                                    "action.compute_folder_size",
                                                ))
                                                .clicked()
                                            {
                                                actions.push(UiAction::ComputeDirSize(
                                                    entry.path.clone(),
                                                ));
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
                                ui.label(format_local_datetime(entry.created));
                                ui.end_row();

                                ui.label(RichText::new(tr(lang, "props.modified")).strong());
                                ui.label(format_local_datetime(entry.modified));
                                ui.end_row();
                            });
                    });

                    ui.add_space(8.0);

                    // Color Tag Picker
                    subcard_frame(palette).show(ui, |ui| {
                        ui.label(
                            RichText::new(tr(lang, "props.tag"))
                                .strong()
                                .color(palette.accent),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            let active_tag = snap.tags.get(&entry.path).copied().or(entry.tag);
                            for tag in TagColor::ALL {
                                let col = ThemePalette::tag_color(tag);
                                let selected = active_tag == Some(tag);
                                let btn = egui::Button::new(
                                    RichText::new(tr(lang, tag.i18n_key()))
                                        .small()
                                        .color(if selected {
                                            contrast_fg(col)
                                        } else {
                                            palette.text_primary
                                        }),
                                )
                                .fill(if selected { col } else { palette.bg_elevated })
                                .stroke(Stroke::new(
                                    if selected { 1.5_f32 } else { 1.0_f32 },
                                    col,
                                ));
                                if ui.add(btn).clicked() {
                                    entry.tag = Some(tag);
                                    actions.push(UiAction::SetTag {
                                        path: entry.path.clone(),
                                        tag: Some(tag),
                                    });
                                }
                            }
                            if active_tag.is_some()
                                && ui.small_button(tr(lang, "tag.clear")).clicked()
                            {
                                entry.tag = None;
                                actions.push(UiAction::SetTag {
                                    path: entry.path.clone(),
                                    tag: None,
                                });
                            }
                        });
                    });

                    ui.add_space(8.0);

                    // Windows Attributes (interactive with failure banner)
                    subcard_frame(palette).show(ui, |ui| {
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

                            if ui.checkbox(&mut ro, "R").changed() {
                                entry.attributes.set(FileAttributes::READONLY, ro);
                                changed = true;
                            }
                            if ui
                                .checkbox(&mut hid, "H")
                                .on_hover_text(tr(lang, "settings.show_hidden"))
                                .changed()
                            {
                                entry.attributes.set(FileAttributes::HIDDEN, hid);
                                changed = true;
                            }
                            if ui
                                .checkbox(&mut sys, "S")
                                .on_hover_text(tr(lang, "settings.show_system_files"))
                                .changed()
                            {
                                entry.attributes.set(FileAttributes::SYSTEM, sys);
                                changed = true;
                            }
                            if ui.checkbox(&mut arch, "A").changed() {
                                entry.attributes.set(FileAttributes::ARCHIVE, arch);
                                changed = true;
                            }

                            if changed {
                                *attributes_error = None;
                                actions.push(UiAction::SetFileAttributes {
                                    path: entry.path.clone(),
                                    attributes: entry.attributes,
                                });
                            }
                        });

                        if let Some(err) = attributes_error.as_deref() {
                            ui.add_space(6.0);
                            egui::Frame::new()
                                .fill(with_alpha(palette.error, 28))
                                .stroke(Stroke::new(1.0_f32, palette.error))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(err).small().color(palette.error));
                                });
                        }
                    });

                    // Checksums & Paste-to-Verify
                    if !entry.is_dir() {
                        ui.add_space(8.0);
                        subcard_frame(palette).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(tr(lang, "tool.hashes"))
                                        .strong()
                                        .color(palette.accent),
                                );
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if computing_hashes {
                                        ui.spinner();
                                    } else if ui
                                        .add(primary_button(
                                            tr(lang, "props.compute_hashes"),
                                            palette.accent,
                                        ))
                                        .clicked()
                                    {
                                        actions.push(UiAction::ComputeHashes(entry.path.clone()));
                                    }
                                });
                            });
                            ui.add_space(6.0);

                            if let Some(h) = hashes {
                                render_hash_row(ui, "BLAKE3", &h.blake3, palette, lang);
                                render_hash_row(ui, "SHA-256", &h.sha256, palette, lang);
                                render_hash_row(ui, "CRC32", &h.crc32, palette, lang);
                            }

                            ui.add_space(6.0);
                            ui.label(RichText::new(tr(lang, "props.verify_hash")).small().strong());
                            ui.add_space(2.0);
                            ui.add(
                                egui::TextEdit::singleline(verify_hash_input)
                                    .desired_width(f32::INFINITY)
                                    .hint_text(tr(lang, "props.verify_hash_placeholder")),
                            );

                            let candidate = verify_hash_input.trim();
                            if !candidate.is_empty() {
                                if let Some(h) = hashes {
                                    let matched_algo = if candidate.eq_ignore_ascii_case(&h.blake3)
                                    {
                                        Some("BLAKE3")
                                    } else if candidate.eq_ignore_ascii_case(&h.sha256) {
                                        Some("SHA-256")
                                    } else if candidate.eq_ignore_ascii_case(&h.crc32) {
                                        Some("CRC32")
                                    } else {
                                        None
                                    };
                                    ui.add_space(4.0);
                                    if let Some(algo) = matched_algo {
                                        ui.label(
                                            RichText::new(format!(
                                                "✓ {} ({algo})",
                                                tr(lang, "props.hash_match")
                                            ))
                                            .small()
                                            .strong()
                                            .color(palette.success),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(format!(
                                                "✕ {}",
                                                tr(lang, "props.hash_mismatch")
                                            ))
                                            .small()
                                            .strong()
                                            .color(palette.error),
                                        );
                                    }
                                }
                            }
                        });
                    }
                });

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{} (Windows)", tr(lang, "action.properties")))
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
        if ui.small_button(tr(lang, "action.copy")).clicked() {
            ui.ctx().copy_text(digest.to_string());
        }
    });
}

fn render_properties_multi_modal(
    ctx: &egui::Context,
    agg: &AggregateProperties,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(tr(lang, "props.multi_title"))
        .id(Id::new("velofm_modal_properties_multi"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .default_size(Vec2::new(500.0, 420.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            subcard_frame(palette).show(ui, |ui| {
                let total_cnt_s = agg.total_count.to_string();
                let files_s = agg.file_count.to_string();
                let dirs_s = agg.dir_count.to_string();

                ui.label(
                    RichText::new(tr_fmt(
                        lang,
                        "props.selected_count",
                        &[("count", &total_cnt_s)],
                    ))
                    .strong()
                    .color(palette.accent),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr_fmt(
                        lang,
                        "props.files_dirs_count",
                        &[("files", &files_s), ("dirs", &dirs_s)],
                    ))
                    .color(palette.text_secondary),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}:", tr(lang, "props.total_size"))).strong());
                    if agg.computing_size {
                        ui.spinner();
                    }
                    ui.label(format!(
                        "{} ({} B)",
                        format_bytes(agg.total_bytes),
                        agg.total_bytes
                    ));
                });
            });

            ui.add_space(8.0);
            subcard_frame(palette).show(ui, |ui| {
                ScrollArea::vertical()
                    .max_height(210.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for path in &agg.paths {
                            ui.label(
                                RichText::new(path.display().to_string())
                                    .small()
                                    .monospace()
                                    .color(palette.text_primary),
                            );
                        }
                    });
            });

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tr(lang, "action.copy_path")).clicked() {
                    let joined = agg
                        .paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\r\n");
                    ui.ctx().copy_text(joined);
                    actions.push(UiAction::CopyPathText(agg.paths.clone()));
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

// ============================================================================
// Confirm Delete, Create Archive, Undo History & Prompt Modals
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
        .fixed_size(Vec2::new(470.0, 300.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            let msg = if permanent {
                tr(lang, "modal.delete_perm_msg")
            } else {
                tr(lang, "modal.delete_trash_msg")
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(msg).strong().color(if permanent {
                        palette.error
                    } else {
                        palette.warning
                    }),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let cnt = paths.len().to_string();
                    ui.label(
                        RichText::new(tr_fmt(lang, "props.selected_count", &[("count", &cnt)]))
                            .small()
                            .color(palette.text_secondary),
                    );
                });
            });
            ui.add_space(6.0);

            subcard_frame(palette).show(ui, |ui| {
                ScrollArea::vertical()
                    .max_height(165.0)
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

            let enter_confirm = ctx.input(|i| i.key_pressed(Key::Enter));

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
                if ui
                    .add(primary_button(confirm_label, palette.error))
                    .clicked()
                    || enter_confirm
                {
                    actions.push(UiAction::ConfirmDelete {
                        paths: paths.to_vec(),
                        permanent,
                    });
                    *close_now = true;
                }
                if ui
                    .button(format!("{} (Esc)", tr(lang, "modal.cancel")))
                    .clicked()
                {
                    *close_now = true;
                }
            });
        });

    if !open {
        *close_now = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_prompt_modal(
    ctx: &egui::Context,
    id_salt: &str,
    title: &str,
    prompt_label: &str,
    context_path: Option<&str>,
    confirm_label: &str,
    value: &mut String,
    palette: &ThemePalette,
    lang: Language,
    close_now: &mut bool,
    on_submit: impl FnOnce(String),
) {
    let mut open = true;
    let mut submit = false;
    let height = if context_path.is_some() { 166.0 } else { 144.0 };

    egui::Window::new(title)
        .id(Id::new(id_salt))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(430.0, height))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            if let Some(path_str) = context_path {
                ui.label(
                    RichText::new(path_str)
                        .small()
                        .monospace()
                        .color(palette.text_muted),
                );
                ui.add_space(4.0);
            }
            ui.label(RichText::new(prompt_label).color(palette.text_secondary));
            ui.add_space(4.0);

            let input_id = Id::new((id_salt, "input"));
            let focus_init_id = Id::new((id_salt, "focus_init"));
            let resp = ui.add(
                egui::TextEdit::singleline(value)
                    .id(input_id)
                    .desired_width(f32::INFINITY),
            );
            let did_init = ctx.data(|d| d.get_temp::<bool>(focus_init_id)).unwrap_or(false);
            if !did_init {
                resp.request_focus();
                ctx.data_mut(|d| d.insert_temp(focus_init_id, true));
            }
            if (resp.lost_focus() || resp.has_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }

            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let valid = !value.trim().is_empty();
                if ui
                    .add_enabled(valid, primary_button(confirm_label, palette.accent))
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
        ctx.data_mut(|d| d.remove::<bool>(Id::new((id_salt, "focus_init"))));
        on_submit(value.trim().to_string());
        *close_now = true;
    } else if !open || *close_now {
        ctx.data_mut(|d| d.remove::<bool>(Id::new((id_salt, "focus_init"))));
        *close_now = true;
    }
}

fn render_create_archive_modal(
    ctx: &egui::Context,
    sources: &[PathBuf],
    dest_dir: &std::path::Path,
    filename: &mut String,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;
    let mut submit = false;

    egui::Window::new(tr(lang, "archive.create_title"))
        .id(Id::new("velofm_modal_create_archive"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(460.0, 210.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            let cnt_s = sources.len().to_string();
            subcard_frame(palette).show(ui, |ui| {
                ui.label(
                    RichText::new(tr_fmt(lang, "props.selected_count", &[("count", &cnt_s)]))
                        .strong()
                        .color(palette.accent),
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "props.location"),
                        dest_dir.display()
                    ))
                    .small()
                    .monospace()
                    .color(palette.text_secondary),
                );
            });

            ui.add_space(8.0);
            ui.label(RichText::new(tr(lang, "archive.filename_prompt")).color(palette.text_primary));
            ui.add_space(4.0);
            let focus_init_id = Id::new("velofm_create_archive_focus_init");
            let resp = ui.add(
                egui::TextEdit::singleline(filename)
                    .id(Id::new("velofm_create_archive_input"))
                    .desired_width(f32::INFINITY),
            );
            let did_init = ctx.data(|d| d.get_temp::<bool>(focus_init_id)).unwrap_or(false);
            if !did_init {
                resp.request_focus();
                ctx.data_mut(|d| d.insert_temp(focus_init_id, true));
            }
            if (resp.lost_focus() || resp.has_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }

            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let valid = !filename.trim().is_empty();
                if ui
                    .add_enabled(
                        valid,
                        primary_button(tr(lang, "archive.create"), palette.accent),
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

    if submit && !filename.trim().is_empty() {
        let mut clean = filename.trim().to_string();
        if !clean.to_ascii_lowercase().ends_with(".zip") {
            clean.push_str(".zip");
        }
        let dest_zip = dest_dir.join(clean);
        actions.push(UiAction::CreateArchive {
            sources: sources.to_vec(),
            dest_zip,
        });
        ctx.data_mut(|d| d.remove::<bool>(Id::new("velofm_create_archive_focus_init")));
        *close_now = true;
    } else if !open || *close_now {
        ctx.data_mut(|d| d.remove::<bool>(Id::new("velofm_create_archive_focus_init")));
        *close_now = true;
    }
}

fn format_undo_entry(lang: Language, act: &UndoAction) -> (&'static str, String) {
    match act {
        UndoAction::Rename { from, to } => (
            tr(lang, "action.rename"),
            format!(
                "{} -> {}",
                from.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| from.display().to_string()),
                to.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| to.display().to_string())
            ),
        ),
        UndoAction::BatchRename { pairs } => (
            tr(lang, "action.batch_rename"),
            tr_fmt(
                lang,
                "props.selected_count",
                &[("count", &pairs.len().to_string())],
            ),
        ),
        UndoAction::CreateFolder { path } => {
            (tr(lang, "action.new_folder"), path.display().to_string())
        }
        UndoAction::CreateFile { path } => {
            (tr(lang, "action.new_file"), path.display().to_string())
        }
        UndoAction::Move { pairs } => (
            tr(lang, "transfer.kind.move"),
            tr_fmt(
                lang,
                "props.selected_count",
                &[("count", &pairs.len().to_string())],
            ),
        ),
        UndoAction::Copy { created_paths } => (
            tr(lang, "action.copy"),
            tr_fmt(
                lang,
                "props.selected_count",
                &[("count", &created_paths.len().to_string())],
            ),
        ),
        UndoAction::Trashed { items } => (
            tr(lang, "sidebar.recycle_bin"),
            tr_fmt(
                lang,
                "props.selected_count",
                &[("count", &items.len().to_string())],
            ),
        ),
    }
}

fn render_undo_history_modal(
    ctx: &egui::Context,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;
    let (undo_stack, redo_stack) = ctx
        .data(|d| d.get_temp::<(Vec<UndoAction>, Vec<UndoAction>)>(Id::new(UNDO_REDO_SNAPSHOT_ID)))
        .unwrap_or_default();

    egui::Window::new(tr(lang, "undo.history"))
        .id(Id::new("velofm_modal_undo_history"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .default_size(Vec2::new(540.0, 400.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !undo_stack.is_empty(),
                        primary_button(
                            format!("{} ({})", tr(lang, "action.undo"), undo_stack.len()),
                            palette.accent,
                        ),
                    )
                    .clicked()
                {
                    actions.push(UiAction::Undo);
                }
                if ui
                    .add_enabled(
                        !redo_stack.is_empty(),
                        egui::Button::new(format!(
                            "{} ({})",
                            tr(lang, "action.redo"),
                            redo_stack.len()
                        )),
                    )
                    .clicked()
                {
                    actions.push(UiAction::Redo);
                }
            });

            ui.add_space(6.0);
            ui.separator();

            if undo_stack.is_empty() && redo_stack.is_empty() {
                ui.add_space(32.0);
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "undo.empty")).color(palette.text_muted),
                    );
                });
            } else {
                ScrollArea::vertical()
                    .max_height(280.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !undo_stack.is_empty() {
                            ui.label(
                                RichText::new(tr(lang, "action.undo"))
                                    .strong()
                                    .color(palette.accent),
                            );
                            ui.add_space(4.0);
                            for act in undo_stack.iter().rev() {
                                let (kind, detail) = format_undo_entry(lang, act);
                                subcard_frame(palette).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(kind)
                                                .small()
                                                .strong()
                                                .color(palette.info),
                                        );
                                        ui.label(
                                            RichText::new(detail)
                                                .small()
                                                .monospace()
                                                .color(palette.text_primary),
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                            }
                        } else {
                            ui.label(
                                RichText::new(tr(lang, "undo.none_left"))
                                    .small()
                                    .color(palette.text_muted),
                            );
                        }

                        if !redo_stack.is_empty() {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(tr(lang, "action.redo"))
                                    .strong()
                                    .color(palette.warning),
                            );
                            ui.add_space(4.0);
                            for act in redo_stack.iter().rev() {
                                let (kind, detail) = format_undo_entry(lang, act);
                                subcard_frame(palette).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(kind)
                                                .small()
                                                .strong()
                                                .color(palette.warning),
                                        );
                                        ui.label(
                                            RichText::new(detail)
                                                .small()
                                                .monospace()
                                                .color(palette.text_secondary),
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                            }
                        }
                    });
            }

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

fn render_confirm_reset_settings_modal(
    ctx: &egui::Context,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let mut open = true;

    egui::Window::new(tr(lang, "settings.reset_all"))
        .id(Id::new("velofm_modal_confirm_reset_settings"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(430.0, 145.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.label(
                RichText::new(tr(lang, "settings.reset_confirm"))
                    .strong()
                    .color(palette.warning),
            );
            ui.add_space(14.0);

            let enter_confirm = ctx.input(|i| i.key_pressed(Key::Enter));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(primary_button(tr(lang, "modal.confirm"), palette.error))
                    .clicked()
                    || enter_confirm
                {
                    actions.push(UiAction::ResetConfig);
                    *close_now = true;
                }
                if ui.button(tr(lang, "modal.cancel")).clicked() {
                    *close_now = true;
                }
            });
        });

    if !open {
        *close_now = true;
    }
}

// ============================================================================
// Transfer Conflict Modal & Authoritative Transfer Queue Window
// ============================================================================

fn render_conflict_modal(
    ctx: &egui::Context,
    conflict: &TransferConflict,
    apply_to_all: &mut bool,
    remaining_pending: usize,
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
        .fixed_size(Vec2::new(540.0, 310.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(lang, "conflict.message"))
                        .strong()
                        .color(palette.warning),
                );
                if remaining_pending > 0 {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let cnt_s = remaining_pending.to_string();
                        ui.label(
                            RichText::new(tr_fmt(
                                lang,
                                "conflict.pending_count",
                                &[("count", &cnt_s)],
                            ))
                            .small()
                            .strong()
                            .color(palette.info),
                        );
                    });
                }
            });
            ui.add_space(6.0);

            subcard_frame(palette).show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "conflict.source"),
                        conflict.source_path.display()
                    ))
                    .small()
                    .monospace(),
                );
                ui.label(
                    RichText::new(format!(
                        "  {} • {}",
                        format_bytes(conflict.source_size),
                        format_local_datetime(conflict.source_modified)
                    ))
                    .small()
                    .color(palette.text_secondary),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "conflict.destination"),
                        conflict.dest_path.display()
                    ))
                    .small()
                    .monospace(),
                );
                ui.label(
                    RichText::new(format!(
                        "  {} • {}",
                        format_bytes(conflict.dest_size),
                        format_local_datetime(conflict.dest_modified)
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
                    .button(tr(lang, "settings.conflict.overwrite_newer"))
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
    transfer_errors: &HashMap<u64, String>,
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

    let has_completed = transfers.iter().any(|j| {
        matches!(
            j.state,
            TransferState::Completed | TransferState::Cancelled | TransferState::Failed
        )
    });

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
        .default_width(390.0)
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let active_s = active_count.to_string();
                ui.label(
                    RichText::new(format!(
                        "{} • {}",
                        tr_fmt(lang, "transfer.active_count", &[("count", &active_s)]),
                        transfers.len()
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
                    if has_completed
                        && ui
                            .small_button(tr(lang, "transfer.clear_completed"))
                            .clicked()
                    {
                        actions.push(UiAction::ClearCompletedTransfers);
                    }
                });
            });

            if collapsed {
                return;
            }
            if transfers.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr(lang, "transfer.empty"))
                        .small()
                        .color(palette.text_muted),
                );
                return;
            }

            ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for job in transfers.iter().rev().take(12) {
                        let kind_lbl = tr(lang, job.kind.i18n_key());
                        let state_lbl = tr(lang, job.state.i18n_key());
                        let state_col = match job.state {
                            TransferState::Failed => palette.error,
                            TransferState::Completed => palette.success,
                            TransferState::Paused | TransferState::WaitingConflict => palette.warning,
                            TransferState::Cancelled => palette.text_muted,
                            TransferState::Running | TransferState::Queued => palette.accent,
                        };
                        let progress = if job.bytes_total > 0 {
                            (job.bytes_done as f32 / job.bytes_total as f32).clamp(0.0, 1.0)
                        } else if job.items_total > 0 {
                            (job.items_done as f32 / job.items_total as f32).clamp(0.0, 1.0)
                        } else if job.state == TransferState::Completed {
                            1.0
                        } else {
                            0.0
                        };

                        subcard_frame(palette).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(kind_lbl).strong().small());
                                ui.label(
                                    RichText::new(state_lbl)
                                        .small()
                                        .strong()
                                        .color(state_col),
                                );
                                ui.label(
                                    RichText::new(&job.current_item)
                                        .small()
                                        .color(palette.text_secondary),
                                );
                            });
                            ui.add(
                                egui::ProgressBar::new(progress)
                                    .show_percentage()
                                    .fill(state_col),
                            );
                            if let Some(err) = transfer_errors.get(&job.id) {
                                ui.label(RichText::new(err).small().color(palette.error));
                            }
                            ui.horizontal(|ui| {
                                let speed_mb = job.bytes_per_sec / (1024.0 * 1024.0);
                                let eta = job
                                    .eta_seconds
                                    .map(|s| format!("{:02}:{:02}", s / 60, s % 60))
                                    .unwrap_or_else(|| "--:--".to_string());
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {} • {speed_mb:.1} MB/s • {eta}",
                                        format_bytes(job.bytes_done),
                                        format_bytes(job.bytes_total)
                                    ))
                                    .small()
                                    .color(palette.text_muted),
                                );
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if matches!(
                                        job.state,
                                        TransferState::Running
                                            | TransferState::Paused
                                            | TransferState::Queued
                                            | TransferState::WaitingConflict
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
                                        } else if job.state != TransferState::WaitingConflict
                                            && ui
                                                .small_button(tr(lang, "transfer.pause"))
                                                .clicked()
                                        {
                                            actions.push(UiAction::PauseTransfer(job.id));
                                        }
                                    } else if !job.destination.as_os_str().is_empty()
                                        && ui
                                            .small_button(tr(lang, "transfer.open_dest"))
                                            .clicked()
                                    {
                                        actions.push(UiAction::OpenTransferDestination(
                                            job.destination.clone(),
                                        ));
                                    }
                                });
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
        });

    if !open {
        if let Ok(mut shared) = shared_state(ctx).lock() {
            shared.show_transfer_popup = false;
        }
        ctx.data_mut(|d| d.insert_temp(collapsed_id, true));
    }
}

// ============================================================================
// Settings Studio (Two-Column, Searchable, 9 Sections)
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
    let screen = ctx.screen_rect();
    let win_size = Vec2::new(
        800.0_f32.min((screen.width() - 32.0).max(560.0)),
        580.0_f32.min((screen.height() - 32.0).max(400.0)),
    );

    let (mut active_section, mut search_query, sys_status, mut sys_loading) = shared_state(ctx)
        .lock()
        .map(|s| {
            (
                s.settings_section,
                s.settings_search.clone(),
                s.system_status,
                s.system_status_loading,
            )
        })
        .unwrap_or((SettingsSection::General, String::new(), None, false));

    if active_section == SettingsSection::System && sys_status.is_none() && !sys_loading {
        sys_loading = true;
        actions.push(UiAction::QuerySystemIntegrationStatus);
    }

    let mut open = true;
    egui::Window::new(tr(lang, "settings.title"))
        .id(Id::new("velofm_modal_settings"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .default_size(win_size)
        .min_size(Vec2::new(620.0, 420.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            let content_height = (win_size.y - 104.0)
                .min((ui.available_height() - 44.0).max(260.0))
                .max(260.0);
            ui.horizontal(|ui| {
                // Left Category Rail (~195px)
                egui::Frame::new()
                    .fill(palette.bg_secondary)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        let inner_rail_h = (content_height - 20.0).max(220.0);
                        ui.vertical(|ui| {
                            ui.set_width(176.0);
                            ui.set_min_height(inner_rail_h);
                            ui.spacing_mut().item_spacing.y = 3.0;

                            ScrollArea::vertical()
                                .id_salt("velofm_settings_rail_scroll")
                                .max_height(inner_rail_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.set_width(176.0);
                                    ui.horizontal(|ui| {
                                        let search_w =
                                            if search_query.is_empty() { 172.0 } else { 144.0 };
                                        ui.add(
                                            egui::TextEdit::singleline(&mut search_query)
                                                .desired_width(search_w)
                                                .hint_text(tr(lang, "settings.search_placeholder")),
                                        );
                                        if !search_query.is_empty() && ui.small_button("×").clicked()
                                        {
                                            search_query.clear();
                                        }
                                    });
                                    ui.add_space(6.0);

                                    for sec in SettingsSection::ALL {
                                        let is_active = active_section == sec
                                            && search_query.trim().is_empty();
                                        let matches_search = search_query.trim().is_empty()
                                            || section_matches_query(lang, sec, &search_query);
                                        let label = tr(lang, sec.i18n_key());

                                        let row_bg = if is_active {
                                            palette.bg_selected
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        let text_col = if !matches_search {
                                            palette.text_muted
                                        } else if is_active {
                                            palette.text_primary
                                        } else {
                                            palette.text_secondary
                                        };

                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(172.0, 26.0),
                                            egui::Sense::click(),
                                        );
                                        if resp.hovered() && !is_active {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(5),
                                                palette.bg_hover,
                                            );
                                        } else if is_active {
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::same(5),
                                                row_bg,
                                            );
                                            let bar = egui::Rect::from_min_size(
                                                rect.min + egui::vec2(2.0, 4.0),
                                                Vec2::new(3.0, rect.height() - 8.0),
                                            );
                                            ui.painter().rect_filled(
                                                bar,
                                                CornerRadius::same(2),
                                                palette.accent,
                                            );
                                        }
                                        ui.painter().text(
                                            rect.left_center() + egui::vec2(12.0, 0.0),
                                            egui::Align2::LEFT_CENTER,
                                            label,
                                            egui::TextStyle::Body.resolve(ui.style()),
                                            text_col,
                                        );
                                        if resp.clicked() {
                                            active_section = sec;
                                            search_query.clear();
                                            if sec == SettingsSection::System
                                                && sys_status.is_none()
                                                && !sys_loading
                                            {
                                                sys_loading = true;
                                                actions
                                                    .push(UiAction::QuerySystemIntegrationStatus);
                                            }
                                        }
                                    }

                                    ui.add_space(6.0);
                                    ui.separator();
                                    ui.add_space(4.0);

                                    if is_resettable_section(active_section)
                                        && ui
                                            .add_sized(
                                                [172.0, 26.0],
                                                egui::Button::new(tr(
                                                    lang,
                                                    "settings.reset_section",
                                                )),
                                            )
                                            .clicked()
                                    {
                                        actions.push(UiAction::ResetConfigSection(active_section));
                                    }
                                    if ui
                                        .add_sized(
                                            [172.0, 26.0],
                                            egui::Button::new(tr(lang, "settings.export")),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::ExportConfig(None));
                                    }
                                    if ui
                                        .add_sized(
                                            [172.0, 26.0],
                                            egui::Button::new(tr(lang, "settings.import")),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::ImportConfig(None));
                                    }
                                    ui.add_space(2.0);
                                    if ui
                                        .add_sized(
                                            [172.0, 26.0],
                                            egui::Button::new(
                                                RichText::new(tr(lang, "settings.reset_all"))
                                                    .color(palette.error),
                                            ),
                                        )
                                        .clicked()
                                    {
                                        actions.push(UiAction::OpenModal(
                                            ActiveModal::ConfirmResetSettings,
                                        ));
                                    }
                                });
                        });
                    });

                ui.add_space(8.0);

                // Right Scrollable Content Area
                ui.vertical(|ui| {
                    let right_w = ui.available_width().max(320.0);
                    ui.set_width(right_w);
                    ui.set_min_height(content_height);
                    ScrollArea::vertical()
                        .id_salt("velofm_settings_content_scroll")
                        .max_height(content_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let needle = search_query.trim().to_ascii_lowercase();
                            if !needle.is_empty() {
                                for sec in SettingsSection::ALL {
                                    if section_matches_query(lang, sec, &needle) {
                                        render_section_header(ui, lang, palette, sec, false, actions);
                                        render_settings_section_body(
                                            ctx,
                                            ui,
                                            sec,
                                            config,
                                            snap,
                                            sys_status,
                                            &mut sys_loading,
                                            actions,
                                        );
                                        ui.add_space(12.0);
                                    }
                                }
                            } else {
                                render_section_header(
                                    ui,
                                    lang,
                                    palette,
                                    active_section,
                                    true,
                                    actions,
                                );
                                render_settings_section_body(
                                    ctx,
                                    ui,
                                    active_section,
                                    config,
                                    snap,
                                    sys_status,
                                    &mut sys_loading,
                                    actions,
                                );
                            }
                        });
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(lang, "modal.close")).clicked() {
                    *close_now = true;
                }
            });
        });

    if let Ok(mut s) = shared_state(ctx).lock() {
        s.settings_section = active_section;
        s.settings_search = search_query;
        s.system_status_loading = sys_loading;
    }

    if !open {
        *close_now = true;
    }
}

fn is_resettable_section(sec: SettingsSection) -> bool {
    matches!(
        sec,
        SettingsSection::General
            | SettingsSection::Appearance
            | SettingsSection::Browsing
            | SettingsSection::FileOps
            | SettingsSection::Performance
            | SettingsSection::PreviewTerminal
    )
}

fn render_section_header(
    ui: &mut Ui,
    lang: Language,
    palette: &ThemePalette,
    sec: SettingsSection,
    show_reset_btn: bool,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr(lang, sec.i18n_key()))
                .size(16.0)
                .strong()
                .color(palette.text_primary),
        );
        if show_reset_btn && is_resettable_section(sec) {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button(tr(lang, "settings.reset_section")).clicked() {
                    actions.push(UiAction::ResetConfigSection(sec));
                }
            });
        }
    });
    ui.add_space(6.0);
}

#[allow(clippy::too_many_arguments)]
fn render_settings_section_body(
    ctx: &egui::Context,
    ui: &mut Ui,
    sec: SettingsSection,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    sys_status: Option<SystemIntegrationStatus>,
    sys_loading: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    match sec {
        SettingsSection::General => render_settings_general(ctx, ui, config, snap, actions),
        SettingsSection::Appearance => render_settings_appearance(ui, config, snap, actions),
        SettingsSection::Browsing => render_settings_browsing(ui, config, snap, actions),
        SettingsSection::FileOps => render_settings_file_ops(ui, config, snap, actions),
        SettingsSection::Performance => render_settings_performance(ui, config, snap, actions),
        SettingsSection::PreviewTerminal => {
            render_settings_preview_terminal(ctx, ui, config, snap, actions)
        }
        SettingsSection::Shortcuts => render_shortcuts_content(ui, snap),
        SettingsSection::System => {
            render_settings_system(ui, snap, sys_status, sys_loading, actions)
        }
        SettingsSection::About => render_about_content(ui, config, snap, actions),
    }
}

fn section_keywords(sec: SettingsSection) -> &'static [&'static str] {
    match sec {
        SettingsSection::General => &[
            "lang.label",
            "settings.startup_mode",
            "settings.startup_path",
            "settings.startup_workspace",
            "settings.restore_tabs",
            "settings.remember_window_size",
            "settings.single_instance",
        ],
        SettingsSection::Appearance => &[
            "theme.label",
            "settings.custom_accent",
            "density.label",
            "settings.font_scale",
            "settings.folder_icons_color",
            "settings.inline_size_bars",
            "settings.status_latency",
            "settings.compact_tab_titles",
        ],
        SettingsSection::Browsing => &[
            "settings.default_view",
            "settings.click_mode",
            "settings.backspace_action",
            "settings.default_sort_col",
            "settings.default_sort_dir",
            "settings.folders_first",
            "settings.natural_sort",
            "settings.show_hidden",
            "settings.show_system_files",
            "settings.show_extensions",
            "settings.date_format",
            "settings.visible_columns",
            "settings.open_archives_internally",
        ],
        SettingsSection::FileOps => &[
            "settings.confirm_delete",
            "settings.confirm_permanent_delete",
            "settings.default_delete_permanent",
            "settings.default_conflict_policy",
            "settings.drag_drop_policy",
            "settings.undo_history_limit",
            "settings.calc_dir_size_props",
        ],
        SettingsSection::Performance => &[
            "settings.enable_thumbnails",
            "settings.thumb_max_mb",
            "settings.thumb_cache_cap",
            "settings.auto_folder_sizes",
            "settings.enable_dir_watcher",
            "settings.watcher_debounce_ms",
            "settings.enable_git_status",
            "settings.skip_cloud_placeholders",
            "settings.clear_thumb_cache",
        ],
        SettingsSection::PreviewTerminal => &[
            "settings.preview_max_kb",
            "settings.preview_markdown_rendered",
            "settings.preview_hex_fallback",
            "settings.syntax_theme",
            "settings.external_terminal",
            "settings.custom_terminal_cmd",
            "settings.external_editor",
            "settings.terminal_default_height",
        ],
        SettingsSection::Shortcuts => &["action.shortcuts"],
        SettingsSection::System => &[
            "settings.default_explorer",
            "settings.context_menu",
            "settings.start_menu_shortcut",
            "update.card_title",
            "update.check_now",
            "update.auto_check",
            "update.auto_download",
            "update.include_prereleases",
            "settings.config_path",
            "settings.open_config_folder",
            "settings.export",
            "settings.import",
            "settings.reset_all",
        ],
        SettingsSection::About => &[
            "settings.about.version",
            "settings.about.arch",
            "settings.about.memory",
            "settings.about.config_file",
            "update.check_now",
        ],
    }
}

fn section_matches_query(lang: Language, sec: SettingsSection, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    if tr(lang, sec.i18n_key()).to_ascii_lowercase().contains(&q) {
        return true;
    }
    if sec == SettingsSection::Shortcuts
        && shortcuts_registry().iter().any(|def| {
            def.keys.to_ascii_lowercase().contains(&q)
                || tr(lang, def.description_key).to_ascii_lowercase().contains(&q)
        })
    {
        return true;
    }
    section_keywords(sec)
        .iter()
        .any(|k| tr(lang, k).to_ascii_lowercase().contains(&q))
}

fn synced_text_buffer(
    ctx: &egui::Context,
    salt: &str,
    config_value: &str,
) -> (String, Id, Id) {
    let buf_id = Id::new((salt, "buf"));
    let synced_id = Id::new((salt, "synced"));
    let prev_synced = ctx.data(|d| d.get_temp::<String>(synced_id));
    let mut buf = ctx
        .data(|d| d.get_temp::<String>(buf_id))
        .unwrap_or_else(|| config_value.to_string());
    if prev_synced.as_deref() != Some(config_value) {
        buf = config_value.to_string();
        ctx.data_mut(|d| {
            d.insert_temp(buf_id, buf.clone());
            d.insert_temp(synced_id, config_value.to_string());
        });
    }
    (buf, buf_id, synced_id)
}

fn render_settings_general(
    ctx: &egui::Context,
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(tr(lang, "lang.label"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for l in [Language::En, Language::Tr] {
                if ui
                    .selectable_label(config.language == l, l.display_name())
                    .clicked()
                {
                    actions.push(UiAction::SetLanguage(l));
                }
            }
        });
    });

    ui.add_space(8.0);

    card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(tr(lang, "settings.startup_mode"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(6.0);

        egui::ComboBox::from_id_salt("velofm_settings_startup_mode")
            .selected_text(tr(lang, config.startup_mode.i18n_key()))
            .show_ui(ui, |ui| {
                for mode in StartupMode::ALL {
                    if ui
                        .selectable_label(config.startup_mode == mode, tr(lang, mode.i18n_key()))
                        .clicked()
                    {
                        actions.push(UiAction::SetStartupMode(mode));
                    }
                }
            });

        ui.add_space(8.0);
        let cfg_path_str = config.startup_path.display().to_string();
        let (mut path_buf, path_buf_id, _) =
            synced_text_buffer(ctx, "velofm_cfg_startup_path", &cfg_path_str);
        ui.label(RichText::new(tr(lang, "settings.startup_path")).small());
        let path_resp = ui.add(
            egui::TextEdit::singleline(&mut path_buf).desired_width(f32::INFINITY),
        );
        if path_resp.changed() {
            ctx.data_mut(|d| d.insert_temp(path_buf_id, path_buf.clone()));
            actions.push(UiAction::SetStartupPath(PathBuf::from(path_buf.trim())));
        }

        ui.add_space(6.0);
        let (mut ws_buf, ws_buf_id, _) = synced_text_buffer(
            ctx,
            "velofm_cfg_startup_ws",
            &config.startup_workspace,
        );
        ui.label(RichText::new(tr(lang, "settings.startup_workspace")).small());
        ui.horizontal(|ui| {
            let ws_resp = ui.add(egui::TextEdit::singleline(&mut ws_buf).desired_width(240.0));
            if ws_resp.changed() {
                ctx.data_mut(|d| d.insert_temp(ws_buf_id, ws_buf.clone()));
                actions.push(UiAction::SetStartupWorkspace(ws_buf.clone()));
            }
            if !config.workspaces.is_empty() {
                egui::ComboBox::from_id_salt("velofm_cfg_startup_ws_pick")
                    .selected_text(&config.startup_workspace)
                    .show_ui(ui, |ui| {
                        for ws in &config.workspaces {
                            if ui
                                .selectable_label(config.startup_workspace == ws.name, &ws.name)
                                .clicked()
                            {
                                ctx.data_mut(|d| d.insert_temp(ws_buf_id, ws.name.clone()));
                                actions.push(UiAction::SetStartupWorkspace(ws.name.clone()));
                            }
                        }
                    });
            }
        });

        ui.add_space(8.0);
        let mut restore_tabs = config.restore_tabs_on_startup;
        if ui
            .checkbox(&mut restore_tabs, tr(lang, "settings.restore_tabs"))
            .changed()
        {
            actions.push(UiAction::SetRestoreTabsOnStartup(restore_tabs));
        }
        let mut remember_size = config.remember_window_size;
        if ui
            .checkbox(&mut remember_size, tr(lang, "settings.remember_window_size"))
            .changed()
        {
            actions.push(UiAction::SetRememberWindowSize(remember_size));
        }
        let mut single_instance = config.single_instance;
        if ui
            .checkbox(&mut single_instance, tr(lang, "settings.single_instance"))
            .changed()
        {
            actions.push(UiAction::SetSingleInstance(single_instance));
        }
    });
}

fn render_settings_appearance(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    // Theme swatch cards
    card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(tr(lang, "theme.label"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for theme in ThemeKind::ALL {
                let p = ThemePalette::from_theme(theme);
                let selected = config.theme == theme;
                let resp = egui::Frame::new()
                    .fill(p.bg_primary)
                    .stroke(Stroke::new(
                        if selected { 2.0_f32 } else { 1.0_f32 },
                        if selected { p.accent } else { p.border },
                    ))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (swatch, _) =
                                ui.allocate_exact_size(Vec2::new(14.0, 14.0), egui::Sense::hover());
                            ui.painter().rect_filled(swatch, 3.0, p.accent);
                            let (sec_sw, _) =
                                ui.allocate_exact_size(Vec2::new(8.0, 14.0), egui::Sense::hover());
                            ui.painter().rect_filled(sec_sw, 2.0, p.bg_elevated);
                            ui.label(
                                RichText::new(tr(lang, theme.i18n_key())).color(p.text_primary),
                            );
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
        ui.label(
            RichText::new(tr(lang, "settings.custom_accent"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (rgb, hex) in ACCENT_PRESETS {
                let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let is_sel = config.custom_accent == Some(rgb);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(24.0, 24.0), egui::Sense::click());
                ui.painter().rect_filled(rect, CornerRadius::same(6), col);
                if is_sel {
                    ui.painter().rect_stroke(
                        rect.expand(2.0),
                        CornerRadius::same(7),
                        Stroke::new(2.0_f32, palette.text_primary),
                        egui::StrokeKind::Outside,
                    );
                }
                if resp.on_hover_text(hex).clicked() {
                    actions.push(UiAction::SetCustomAccent(Some(rgb)));
                }
            }
            if ui
                .add_enabled(
                    config.custom_accent.is_some(),
                    egui::Button::new(tr(lang, "settings.reset_accent")),
                )
                .clicked()
            {
                actions.push(UiAction::SetCustomAccent(None));
            }
        });
    });

    ui.add_space(8.0);

    // Density & Typography
    card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(tr(lang, "density.label"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for density in UiDensity::ALL {
                let label = format!(
                    "{} ({:.1}px)",
                    tr(lang, density.i18n_key()),
                    density.font_size()
                );
                if ui
                    .selectable_label(config.density == density, label)
                    .clicked()
                {
                    actions.push(UiAction::SetDensity(density));
                }
            }
        });

        ui.add_space(8.0);
        let mut scale = config.font_scale.clamp(0.85, 1.35);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.font_scale"));
            if ui
                .add(
                    egui::Slider::new(&mut scale, 0.85..=1.35)
                        .step_by(0.05)
                        .fixed_decimals(2),
                )
                .changed()
            {
                actions.push(UiAction::SetFontScale(scale));
            }
        });
    });

    ui.add_space(8.0);

    // Visual chrome toggles
    card_frame(palette).show(ui, |ui| {
        let mut folder_col = config.show_folder_icons_color;
        if ui
            .checkbox(&mut folder_col, tr(lang, "settings.folder_icons_color"))
            .changed()
        {
            actions.push(UiAction::SetShowFolderIconsColor(folder_col));
        }
        let mut size_bars = config.show_inline_size_bars;
        if ui
            .checkbox(&mut size_bars, tr(lang, "settings.inline_size_bars"))
            .changed()
        {
            actions.push(UiAction::SetShowInlineSizeBars(size_bars));
        }
        let mut status_lat = config.show_status_latency;
        if ui
            .checkbox(&mut status_lat, tr(lang, "settings.status_latency"))
            .changed()
        {
            actions.push(UiAction::SetShowStatusLatency(status_lat));
        }
        let mut compact_tabs = config.compact_tab_titles;
        if ui
            .checkbox(&mut compact_tabs, tr(lang, "settings.compact_tab_titles"))
            .changed()
        {
            actions.push(UiAction::SetCompactTabTitles(compact_tabs));
        }
    });
}

fn render_settings_browsing(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    card_frame(palette).show(ui, |ui| {
        egui::Grid::new("velofm_browsing_grid")
            .num_columns(2)
            .spacing([18.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr(lang, "settings.default_view"));
                ui.horizontal(|ui| {
                    for (mode, key) in [
                        (ViewMode::Details, "view.details"),
                        (ViewMode::Grid, "view.grid"),
                        (ViewMode::CompactList, "view.compact"),
                    ] {
                        if ui
                            .selectable_label(config.default_view_mode == mode, tr(lang, key))
                            .clicked()
                        {
                            actions.push(UiAction::SetDefaultViewMode(mode));
                        }
                    }
                });
                ui.end_row();

                ui.label(tr(lang, "settings.click_mode"));
                ui.horizontal(|ui| {
                    for mode in ClickMode::ALL {
                        if ui
                            .selectable_label(config.click_mode == mode, tr(lang, mode.i18n_key()))
                            .clicked()
                        {
                            actions.push(UiAction::SetClickMode(mode));
                        }
                    }
                });
                ui.end_row();

                ui.label(tr(lang, "settings.backspace_action"));
                ui.horizontal(|ui| {
                    for act in BackspaceAction::ALL {
                        if ui
                            .selectable_label(
                                config.backspace_action == act,
                                tr(lang, act.i18n_key()),
                            )
                            .clicked()
                        {
                            actions.push(UiAction::SetBackspaceAction(act));
                        }
                    }
                });
                ui.end_row();

                ui.label(tr(lang, "settings.default_sort_col"));
                ui.horizontal(|ui| {
                    for (col, key) in [
                        (SortColumn::Name, "col.name"),
                        (SortColumn::Size, "col.size"),
                        (SortColumn::Modified, "col.modified"),
                        (SortColumn::Type, "col.type"),
                        (SortColumn::Extension, "col.ext"),
                    ] {
                        if ui
                            .selectable_label(config.default_sort_col == col, tr(lang, key))
                            .clicked()
                        {
                            actions.push(UiAction::SetDefaultSort {
                                col,
                                dir: config.default_sort_dir,
                            });
                        }
                    }
                });
                ui.end_row();

                ui.label(tr(lang, "settings.default_sort_dir"));
                ui.horizontal(|ui| {
                    for (dir, key) in [
                        (SortDirection::Ascending, "settings.sort_asc"),
                        (SortDirection::Descending, "settings.sort_desc"),
                    ] {
                        if ui
                            .selectable_label(config.default_sort_dir == dir, tr(lang, key))
                            .clicked()
                        {
                            actions.push(UiAction::SetDefaultSort {
                                col: config.default_sort_col,
                                dir,
                            });
                        }
                    }
                });
                ui.end_row();

                ui.label(tr(lang, "settings.date_format"));
                ui.horizontal(|ui| {
                    for fmt in DateFormat::ALL {
                        if ui
                            .selectable_label(config.date_format == fmt, tr(lang, fmt.i18n_key()))
                            .clicked()
                        {
                            actions.push(UiAction::SetDateFormat(fmt));
                        }
                    }
                });
                ui.end_row();
            });
    });

    ui.add_space(8.0);

    card_frame(palette).show(ui, |ui| {
        let mut folders_first = config.folders_first;
        if ui
            .checkbox(&mut folders_first, tr(lang, "settings.folders_first"))
            .changed()
        {
            actions.push(UiAction::ToggleFoldersFirst);
        }
        let mut natural_sort = config.natural_sort;
        if ui
            .checkbox(&mut natural_sort, tr(lang, "settings.natural_sort"))
            .changed()
        {
            actions.push(UiAction::SetNaturalSort(natural_sort));
        }
        let mut show_hidden = config.show_hidden;
        if ui
            .checkbox(&mut show_hidden, tr(lang, "settings.show_hidden"))
            .changed()
        {
            actions.push(UiAction::ToggleHidden);
        }
        let mut show_sys = config.show_system_files;
        if ui
            .checkbox(&mut show_sys, tr(lang, "settings.show_system_files"))
            .changed()
        {
            actions.push(UiAction::SetShowSystemFiles(show_sys));
        }
        let mut show_ext = config.show_extensions;
        if ui
            .checkbox(&mut show_ext, tr(lang, "settings.show_extensions"))
            .changed()
        {
            actions.push(UiAction::ToggleExtensions);
        }
        let mut open_archives = config.open_archives_internally;
        if ui
            .checkbox(
                &mut open_archives,
                tr(lang, "settings.open_archives_internally"),
            )
            .changed()
        {
            actions.push(UiAction::SetOpenArchivesInternally(open_archives));
        }
    });

    ui.add_space(8.0);

    card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(tr(lang, "settings.visible_columns"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for col in DetailsColumn::ALL {
                let mut vis = config.visible_columns.is_visible(col);
                if ui.checkbox(&mut vis, tr(lang, col.i18n_key())).changed() {
                    actions.push(UiAction::ToggleColumn(col));
                }
            }
        });
    });
}

fn render_settings_file_ops(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    card_frame(palette).show(ui, |ui| {
        let mut confirm_del = config.confirm_delete;
        if ui
            .checkbox(&mut confirm_del, tr(lang, "settings.confirm_delete"))
            .changed()
        {
            actions.push(UiAction::SetConfirmDelete(confirm_del));
        }
        let mut confirm_perm = config.confirm_permanent_delete;
        if ui
            .checkbox(
                &mut confirm_perm,
                tr(lang, "settings.confirm_permanent_delete"),
            )
            .changed()
        {
            actions.push(UiAction::SetConfirmPermanentDelete(confirm_perm));
        }
        let mut default_perm = config.default_delete_permanent;
        if ui
            .checkbox(
                &mut default_perm,
                tr(lang, "settings.default_delete_permanent"),
            )
            .changed()
        {
            actions.push(UiAction::SetDefaultDeletePermanent(default_perm));
        }
        let mut calc_props = config.calculate_dir_size_on_properties;
        if ui
            .checkbox(&mut calc_props, tr(lang, "settings.calc_dir_size_props"))
            .changed()
        {
            actions.push(UiAction::SetCalcDirSizeOnProperties(calc_props));
        }
    });

    ui.add_space(8.0);

    card_frame(palette).show(ui, |ui| {
        ui.label(tr(lang, "settings.default_conflict_policy"));
        ui.add_space(4.0);
        egui::ComboBox::from_id_salt("velofm_cfg_conflict_policy")
            .selected_text(tr(lang, config.default_conflict_policy.i18n_key()))
            .show_ui(ui, |ui| {
                for pol in ConflictPolicy::ALL {
                    if ui
                        .selectable_label(
                            config.default_conflict_policy == pol,
                            tr(lang, pol.i18n_key()),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::SetDefaultConflictPolicy(pol));
                    }
                }
            });

        ui.add_space(8.0);
        ui.label(tr(lang, "settings.drag_drop_policy"));
        ui.add_space(4.0);
        egui::ComboBox::from_id_salt("velofm_cfg_dnd_policy")
            .selected_text(tr(lang, config.drag_drop_policy.i18n_key()))
            .show_ui(ui, |ui| {
                for pol in DragDropPolicy::ALL {
                    if ui
                        .selectable_label(config.drag_drop_policy == pol, tr(lang, pol.i18n_key()))
                        .clicked()
                    {
                        actions.push(UiAction::SetDragDropPolicy(pol));
                    }
                }
            });

        ui.add_space(8.0);
        let mut undo_limit = config.undo_history_limit.clamp(10, 500);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.undo_history_limit"));
            if ui
                .add(egui::Slider::new(&mut undo_limit, 10..=500))
                .changed()
            {
                actions.push(UiAction::SetUndoHistoryLimit(undo_limit));
            }
        });
    });
}

fn render_settings_performance(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    card_frame(palette).show(ui, |ui| {
        let mut enable_thumbs = config.enable_thumbnails;
        if ui
            .checkbox(&mut enable_thumbs, tr(lang, "settings.enable_thumbnails"))
            .changed()
        {
            actions.push(UiAction::SetEnableThumbnails(enable_thumbs));
        }

        let mut max_mb = config.thumbnail_max_file_mb.clamp(1, 512);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.thumb_max_mb"));
            if ui.add(egui::Slider::new(&mut max_mb, 1..=512)).changed() {
                actions.push(UiAction::SetThumbnailMaxFileMb(max_mb));
            }
        });

        let mut cap = config.thumbnail_cache_capacity.clamp(16, 2048);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.thumb_cache_cap"));
            if ui.add(egui::Slider::new(&mut cap, 16..=2048)).changed() {
                actions.push(UiAction::SetThumbnailCacheCapacity(cap));
            }
        });

        ui.add_space(4.0);
        if ui.button(tr(lang, "settings.clear_thumb_cache")).clicked() {
            if let Ok(mut s) = shared_state(ui.ctx()).lock() {
                s.clear_thumbnail_cache_requested = true;
            }
            actions.push(UiAction::ClearThumbnailCache);
        }
    });

    ui.add_space(8.0);

    card_frame(palette).show(ui, |ui| {
        ui.label(tr(lang, "settings.auto_folder_sizes"));
        ui.add_space(4.0);
        egui::ComboBox::from_id_salt("velofm_cfg_auto_folder_sizes")
            .selected_text(tr(lang, config.auto_folder_sizes.i18n_key()))
            .show_ui(ui, |ui| {
                for mode in AutoFolderSizeMode::ALL {
                    if ui
                        .selectable_label(
                            config.auto_folder_sizes == mode,
                            tr(lang, mode.i18n_key()),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::SetAutoFolderSizes(mode));
                    }
                }
            });

        ui.add_space(8.0);
        let mut watcher = config.enable_dir_watcher;
        if ui
            .checkbox(&mut watcher, tr(lang, "settings.enable_dir_watcher"))
            .changed()
        {
            actions.push(UiAction::SetEnableDirWatcher(watcher));
        }

        let mut debounce = config.watcher_debounce_ms.clamp(50, 1000);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.watcher_debounce_ms"));
            if ui
                .add_enabled(watcher, egui::Slider::new(&mut debounce, 50..=1000))
                .changed()
            {
                actions.push(UiAction::SetWatcherDebounceMs(debounce));
            }
        });

        let mut git_status = config.enable_git_status;
        if ui
            .checkbox(&mut git_status, tr(lang, "settings.enable_git_status"))
            .changed()
        {
            actions.push(UiAction::SetEnableGitStatus(git_status));
        }

        let mut skip_cloud = config.skip_cloud_placeholders;
        if ui
            .checkbox(
                &mut skip_cloud,
                tr(lang, "settings.skip_cloud_placeholders"),
            )
            .changed()
        {
            actions.push(UiAction::SetSkipCloudPlaceholders(skip_cloud));
        }
    });
}

fn render_settings_preview_terminal(
    ctx: &egui::Context,
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    warm_syntax_assets();
    let theme_choices: Vec<String> = if is_syntax_assets_ready() {
        CACHED_SYNTAX_THEMES
            .get_or_init(available_syntax_themes)
            .clone()
    } else {
        let mut defaults: Vec<String> = FALLBACK_SYNTAX_THEMES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        if !defaults.iter().any(|t| t == &config.syntax_theme) {
            defaults.insert(0, config.syntax_theme.clone());
        }
        defaults
    };

    card_frame(palette).show(ui, |ui| {
        let mut max_kb = config.preview_max_kb.clamp(64, 4096);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.preview_max_kb"));
            if ui.add(egui::Slider::new(&mut max_kb, 64..=4096)).changed() {
                actions.push(UiAction::SetPreviewMaxKb(max_kb));
            }
        });

        let mut md_rendered = config.preview_markdown_rendered;
        if ui
            .checkbox(
                &mut md_rendered,
                tr(lang, "settings.preview_markdown_rendered"),
            )
            .changed()
        {
            actions.push(UiAction::SetPreviewMarkdownRendered(md_rendered));
        }

        let mut hex_fallback = config.preview_hex_fallback;
        if ui
            .checkbox(&mut hex_fallback, tr(lang, "settings.preview_hex_fallback"))
            .changed()
        {
            actions.push(UiAction::SetPreviewHexFallback(hex_fallback));
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.syntax_theme"));
            egui::ComboBox::from_id_salt("velofm_cfg_syntax_theme")
                .selected_text(&config.syntax_theme)
                .show_ui(ui, |ui| {
                    for name in &theme_choices {
                        if ui
                            .selectable_label(&config.syntax_theme == name, name)
                            .clicked()
                        {
                            actions.push(UiAction::SetSyntaxTheme(name.clone()));
                        }
                    }
                });
        });
    });

    ui.add_space(8.0);

    card_frame(palette).show(ui, |ui| {
        ui.label(tr(lang, "settings.external_terminal"));
        ui.add_space(4.0);
        egui::ComboBox::from_id_salt("velofm_cfg_ext_terminal")
            .selected_text(tr(lang, config.external_terminal.i18n_key()))
            .show_ui(ui, |ui| {
                for term in TerminalApp::ALL {
                    if ui
                        .selectable_label(config.external_terminal == term, tr(lang, term.i18n_key()))
                        .clicked()
                    {
                        actions.push(UiAction::SetExternalTerminal(term));
                    }
                }
            });

        if config.external_terminal == TerminalApp::Custom {
            ui.add_space(6.0);
            let (mut cmd_buf, cmd_buf_id, _) = synced_text_buffer(
                ctx,
                "velofm_cfg_custom_term_cmd",
                &config.custom_terminal_command,
            );
            ui.label(RichText::new(tr(lang, "settings.custom_terminal_cmd")).small());
            if ui
                .add(egui::TextEdit::singleline(&mut cmd_buf).desired_width(f32::INFINITY))
                .changed()
            {
                ctx.data_mut(|d| d.insert_temp(cmd_buf_id, cmd_buf.clone()));
                actions.push(UiAction::SetCustomTerminalCommand(cmd_buf));
            }
        }

        ui.add_space(6.0);
        let (mut editor_buf, editor_buf_id, _) =
            synced_text_buffer(ctx, "velofm_cfg_ext_editor", &config.external_editor);
        ui.label(RichText::new(tr(lang, "settings.external_editor")).small());
        if ui
            .add(egui::TextEdit::singleline(&mut editor_buf).desired_width(f32::INFINITY))
            .changed()
        {
            ctx.data_mut(|d| d.insert_temp(editor_buf_id, editor_buf.clone()));
            actions.push(UiAction::SetExternalEditor(editor_buf));
        }

        ui.add_space(8.0);
        let mut term_h = config.terminal_default_height.clamp(120.0, 720.0);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.terminal_default_height"));
            if ui
                .add(
                    egui::Slider::new(&mut term_h, 120.0..=720.0)
                        .step_by(10.0)
                        .fixed_decimals(0),
                )
                .changed()
            {
                actions.push(UiAction::SetTerminalDefaultHeight(term_h));
            }
        });
    });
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
        .default_size(Vec2::new(660.0, 500.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .max_height(420.0)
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

    let (mut query, mut active_cat) = shared_state(ui.ctx())
        .lock()
        .map(|s| (s.shortcuts_search.clone(), s.shortcuts_category))
        .unwrap_or((String::new(), None));

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut query)
                .desired_width(220.0)
                .hint_text(tr(lang, "shortcut.search_placeholder")),
        );
        if !query.is_empty() && ui.small_button("×").clicked() {
            query.clear();
        }
    });
    ui.add_space(6.0);

    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(active_cat.is_none(), tr(lang, "shortcut.all_categories"))
            .clicked()
        {
            active_cat = None;
        }
        for cat in ShortcutCategory::ALL {
            if ui
                .selectable_label(active_cat == Some(cat), tr(lang, cat.i18n_key()))
                .clicked()
            {
                active_cat = Some(cat);
            }
        }
    });

    if let Ok(mut s) = shared_state(ui.ctx()).lock() {
        s.shortcuts_search = query.clone();
        s.shortcuts_category = active_cat;
    }

    ui.add_space(8.0);
    let needle = query.trim().to_ascii_lowercase();

    for cat in ShortcutCategory::ALL {
        if let Some(filter_cat) = active_cat {
            if filter_cat != cat {
                continue;
            }
        }
        let matching: Vec<_> = shortcuts_registry()
            .iter()
            .filter(|def| {
                def.category == cat
                    && (needle.is_empty()
                        || def.keys.to_ascii_lowercase().contains(&needle)
                        || tr(lang, def.description_key)
                            .to_ascii_lowercase()
                            .contains(&needle))
            })
            .collect();
        if matching.is_empty() {
            continue;
        }

        card_frame(palette).show(ui, |ui| {
            ui.label(
                RichText::new(tr(lang, cat.i18n_key()))
                    .strong()
                    .color(palette.accent),
            );
            ui.add_space(4.0);
            egui::Grid::new(("velofm_shortcuts_grid", cat))
                .num_columns(2)
                .striped(true)
                .spacing([18.0, 5.0])
                .show(ui, |ui| {
                    for def in matching {
                        egui::Frame::new()
                            .fill(palette.bg_secondary)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(7, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(def.keys)
                                        .small()
                                        .monospace()
                                        .color(palette.info),
                                );
                            });
                        ui.label(
                            RichText::new(tr(lang, def.description_key))
                                .color(palette.text_primary),
                        );
                        ui.end_row();
                    }
                });
        });
        ui.add_space(8.0);
    }
}

fn render_settings_system(
    ui: &mut Ui,
    snap: &UiContextSnapshot<'_>,
    sys_status: Option<SystemIntegrationStatus>,
    sys_loading: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let status = sys_status.unwrap_or_default();

    // Windows Default Explorer & Shell Integration (async via UiAction only!)
    card_frame(palette).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(lang, "settings.default_explorer"))
                    .strong()
                    .color(palette.accent),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if *sys_loading {
                    ui.spinner();
                } else if ui.small_button(tr(lang, "nav.refresh")).clicked() {
                    *sys_loading = true;
                    actions.push(UiAction::QuerySystemIntegrationStatus);
                }
            });
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let (badge, col) = if status.is_default_explorer {
                (tr(lang, "settings.status_active"), palette.success)
            } else {
                (tr(lang, "settings.status_inactive"), palette.text_secondary)
            };
            ui.label(RichText::new(badge).strong().color(col));

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if !status.is_default_explorer {
                    if ui
                        .add(primary_button(
                            tr(lang, "settings.set_default_explorer"),
                            palette.accent,
                        ))
                        .clicked()
                    {
                        *sys_loading = true;
                        actions.push(UiAction::InstallDefaultFileManager);
                    }
                } else if ui
                    .button(tr(lang, "settings.restore_explorer"))
                    .clicked()
                {
                    *sys_loading = true;
                    actions.push(UiAction::UninstallDefaultFileManager);
                }
            });
        });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.context_menu"));
            let ctx_badge = if status.has_context_menu {
                tr(lang, "settings.status_active")
            } else {
                tr(lang, "settings.status_inactive")
            };
            ui.label(
                RichText::new(ctx_badge)
                    .small()
                    .strong()
                    .color(if status.has_context_menu {
                        palette.success
                    } else {
                        palette.text_muted
                    }),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr(lang, "context.open_with_velofm")).clicked() {
                    *sys_loading = true;
                    actions.push(UiAction::ToggleContextMenu(!status.has_context_menu));
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.start_menu_shortcut"));
            let sm_badge = if status.has_start_menu_shortcut {
                tr(lang, "settings.status_active")
            } else {
                tr(lang, "settings.status_inactive")
            };
            ui.label(
                RichText::new(sm_badge)
                    .small()
                    .color(if status.has_start_menu_shortcut {
                        palette.success
                    } else {
                        palette.text_muted
                    }),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(tr(lang, "settings.start_menu_shortcut"))
                    .clicked()
                {
                    *sys_loading = true;
                    actions.push(UiAction::CreateStartMenuShortcut);
                }
            });
        });
    });

    ui.add_space(8.0);

    // Auto-Updater Card
    render_updates_card(ui, snap.config, snap, actions);

    ui.add_space(8.0);

    // Configuration File & Maintenance
    card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(tr(lang, "settings.config_path"))
                .strong()
                .color(palette.accent),
        );
        ui.add_space(4.0);
        let cfg_p = config_path().display().to_string();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&cfg_p)
                    .small()
                    .monospace()
                    .color(palette.text_secondary),
            );
            if ui.small_button(tr(lang, "action.copy")).clicked() {
                ui.ctx().copy_text(cfg_p);
            }
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(lang, "settings.open_config_folder")).clicked() {
                actions.push(UiAction::OpenConfigFolder);
            }
            if ui.button(tr(lang, "settings.export")).clicked() {
                actions.push(UiAction::ExportConfig(None));
            }
            if ui.button(tr(lang, "settings.import")).clicked() {
                actions.push(UiAction::ImportConfig(None));
            }
            if ui.button(tr(lang, "settings.clear_recent_paths")).clicked() {
                actions.push(UiAction::ClearRecentPaths);
            }
            if ui
                .add(primary_button(tr(lang, "settings.reset_all"), palette.error))
                .clicked()
            {
                actions.push(UiAction::OpenModal(ActiveModal::ConfirmResetSettings));
            }
        });
    });
}

fn render_about_content(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let update_state = shared_state(ui.ctx())
        .lock()
        .map(|s| s.update_state.clone())
        .unwrap_or_default();

    card_frame(palette).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} v{}", tr(lang, "app.title"), env!("CARGO_PKG_VERSION")))
                    .size(snap.density.font_size() + 5.0)
                    .strong()
                    .color(palette.accent),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                match &update_state {
                    UpdateState::Checking => {
                        ui.spinner();
                        ui.label(RichText::new(tr(lang, "update.checking")).small().color(palette.text_secondary));
                    }
                    UpdateState::ReadyToInstall { release, .. } => {
                        if ui
                            .add(primary_button(
                                tr(lang, "update.restart_apply"),
                                palette.success,
                            ))
                            .clicked()
                        {
                            actions.push(UiAction::InstallAndRestartUpdate);
                        }
                        ui.label(
                            RichText::new(tr_fmt(lang, "update.ready_badge", &[("version", &release.version)]))
                                .small()
                                .strong()
                                .color(palette.success),
                        );
                    }
                    UpdateState::Available(release) => {
                        if ui
                            .add(primary_button(
                                tr(lang, "update.view_details"),
                                palette.accent,
                            ))
                            .clicked()
                        {
                            actions.push(UiAction::OpenUpdateModal);
                        }
                        ui.label(
                            RichText::new(tr_fmt(lang, "update.available_badge", &[("version", &release.version)]))
                                .small()
                                .strong()
                                .color(palette.accent),
                        );
                    }
                    UpdateState::Downloading { downloaded_bytes, total_bytes, .. } => {
                        let pct = total_bytes
                            .filter(|&t| t > 0)
                            .map(|t| ((*downloaded_bytes as f64 / t as f64) * 100.0).clamp(0.0, 100.0))
                            .unwrap_or(0.0);
                        let pct_s = format!("{pct:.0}");
                        if ui.small_button(tr(lang, "update.view_details")).clicked() {
                            actions.push(UiAction::OpenUpdateModal);
                        }
                        ui.label(
                            RichText::new(tr_fmt(lang, "update.downloading_pct", &[("pct", &pct_s)]))
                                .small()
                                .color(palette.accent),
                        );
                    }
                    UpdateState::Verifying { .. } => {
                        ui.spinner();
                        ui.label(RichText::new(tr(lang, "update.verifying")).small().color(palette.warning));
                    }
                    UpdateState::UpToDate { .. } => {
                        if ui.small_button(tr(lang, "update.check_now")).clicked() {
                            actions.push(UiAction::CheckForUpdates { manual: true });
                        }
                        ui.label(RichText::new(tr(lang, "update.up_to_date")).small().color(palette.success));
                    }
                    UpdateState::Error(_) => {
                        if ui.small_button(tr(lang, "update.check_now")).clicked() {
                            actions.push(UiAction::CheckForUpdates { manual: true });
                        }
                        ui.label(RichText::new(tr(lang, "update.status_error")).small().color(palette.error));
                    }
                    UpdateState::Idle => {
                        if ui.small_button(tr(lang, "update.check_now")).clicked() {
                            actions.push(UiAction::CheckForUpdates { manual: true });
                        }
                    }
                }
            });
        });
        ui.add_space(8.0);

        egui::Grid::new("velofm_about_grid")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new(tr(lang, "settings.about.version")).strong());
                ui.label(
                    RichText::new(env!("CARGO_PKG_VERSION"))
                        .monospace()
                        .color(palette.text_primary),
                );
                ui.end_row();

                ui.label(RichText::new(tr(lang, "settings.about.arch")).strong());
                ui.label(
                    RichText::new(format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH))
                        .monospace()
                        .color(palette.text_primary),
                );
                ui.end_row();

                if let Some(mb) = crate::platform::windows_api::current_process_memory_mb() {
                    ui.label(RichText::new(tr(lang, "settings.about.memory")).strong());
                    ui.label(
                        RichText::new(format!("{mb:.1} MB"))
                            .monospace()
                            .color(palette.success),
                    );
                    ui.end_row();
                }

                ui.label(RichText::new(tr(lang, "settings.about.config_file")).strong());
                ui.label(
                    RichText::new(config_path().display().to_string())
                        .small()
                        .monospace()
                        .color(palette.text_secondary),
                );
                ui.end_row();

                ui.label(RichText::new(tr(lang, "settings.enable_dir_watcher")).strong());
                let watcher_lbl = if config.enable_dir_watcher {
                    format!(
                        "{} ({} ms)",
                        tr(lang, "settings.status_active"),
                        config.watcher_debounce_ms
                    )
                } else {
                    tr(lang, "settings.status_inactive").to_string()
                };
                ui.label(RichText::new(watcher_lbl).small().color(palette.text_secondary));
                ui.end_row();

                ui.label(RichText::new(tr(lang, "settings.enable_git_status")).strong());
                ui.label(
                    RichText::new(if config.enable_git_status {
                        tr(lang, "settings.status_active")
                    } else {
                        tr(lang, "settings.status_inactive")
                    })
                    .small()
                    .color(palette.text_secondary),
                );
                ui.end_row();
            });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "eframe / egui 0.31 • rayon • blake3 • sha2 • crc32fast • syntect • nucleo-matcher • walkdir • ignore",
            )
            .small()
            .monospace()
            .color(palette.text_muted),
        );
    });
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

    egui::Window::new(tr(lang, "sidebar.recycle_bin"))
        .id(Id::new("velofm_modal_recycle_bin"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .default_size(Vec2::new(660.0, 480.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(filter)
                        .desired_width(240.0)
                        .hint_text(tr(lang, "nav.filter_placeholder")),
                );
                if ui.button(tr(lang, "nav.refresh")).clicked() {
                    actions.push(UiAction::RefreshRecycleBin);
                }
                if loading {
                    ui.spinner();
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(primary_button(
                            tr(lang, "sidebar.empty_recycle_bin"),
                            palette.error,
                        ))
                        .clicked()
                    {
                        actions.push(UiAction::EmptyRecycleBin);
                    }
                    if ui
                        .add_enabled(
                            !selected.is_empty(),
                            egui::Button::new(tr(lang, "sidebar.restore_recycle")),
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
                    .small_button(tr(lang, "action.clear_selection"))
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
                        RichText::new(tr(lang, "status.empty_dir")).color(palette.text_muted),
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
                if ui.button(tr(lang, "action.reveal_explorer")).clicked() {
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

// ============================================================================
// Auto-Updater Card (Settings) & Dedicated Update Dialog
// ============================================================================

fn format_unix_timestamp_short(unix_secs: i64, lang: Language) -> String {
    if unix_secs <= 0 {
        return tr(lang, "update.never_checked").to_string();
    }
    DateTime::<Utc>::from_timestamp(unix_secs, 0)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| tr(lang, "update.never_checked").to_string())
}

fn format_release_date(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "—".to_string();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string();
    }
    trimmed.chars().take(10).collect()
}

fn render_updates_card(
    ui: &mut Ui,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let update_state = shared_state(ui.ctx())
        .lock()
        .map(|s| s.update_state.clone())
        .unwrap_or_default();

    card_frame(palette).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(lang, "update.card_title"))
                    .strong()
                    .color(palette.accent),
            );
            ui.label(
                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .small()
                    .monospace()
                    .color(palette.text_secondary),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let busy = matches!(
                    update_state,
                    UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Verifying { .. }
                );
                if matches!(update_state, UpdateState::Checking | UpdateState::Verifying { .. }) {
                    ui.spinner();
                }
                if ui
                    .add_enabled(!busy, egui::Button::new(tr(lang, "update.check_now")))
                    .clicked()
                {
                    actions.push(UiAction::CheckForUpdates { manual: true });
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    tr(lang, "update.last_checked"),
                    format_unix_timestamp_short(config.last_update_check_unix, lang)
                ))
                .small()
                .color(palette.text_muted),
            );
            ui.separator();
            match &update_state {
                UpdateState::Idle => {}
                UpdateState::Checking => {
                    ui.label(RichText::new(tr(lang, "update.checking")).small().color(palette.accent));
                }
                UpdateState::UpToDate { .. } => {
                    ui.label(RichText::new(tr(lang, "update.up_to_date")).small().color(palette.success));
                }
                UpdateState::Available(rel) => {
                    ui.label(
                        RichText::new(tr_fmt(lang, "update.available_badge", &[("version", &rel.version)]))
                            .small()
                            .strong()
                            .color(palette.accent),
                    );
                }
                UpdateState::Downloading { downloaded_bytes, total_bytes, .. } => {
                    let pct = total_bytes
                        .filter(|&t| t > 0)
                        .map(|t| ((*downloaded_bytes as f64 / t as f64) * 100.0).clamp(0.0, 100.0))
                        .unwrap_or(0.0);
                    let pct_s = format!("{pct:.0}");
                    ui.label(
                        RichText::new(tr_fmt(lang, "update.downloading_pct", &[("pct", &pct_s)]))
                            .small()
                            .color(palette.accent),
                    );
                }
                UpdateState::Verifying { .. } => {
                    ui.label(RichText::new(tr(lang, "update.verifying")).small().color(palette.warning));
                }
                UpdateState::ReadyToInstall { release, .. } => {
                    ui.label(
                        RichText::new(tr_fmt(lang, "update.ready_badge", &[("version", &release.version)]))
                            .small()
                            .strong()
                            .color(palette.success),
                    );
                }
                UpdateState::Error(err) => {
                    ui.label(RichText::new(err).small().color(palette.error));
                }
            }
        });

        ui.add_space(6.0);
        let mut auto_check = config.auto_check_updates;
        if ui.checkbox(&mut auto_check, tr(lang, "update.auto_check")).changed() {
            actions.push(UiAction::SetAutoCheckUpdates(auto_check));
        }
        let mut auto_dl = config.auto_download_updates;
        if ui.checkbox(&mut auto_dl, tr(lang, "update.auto_download")).changed() {
            actions.push(UiAction::SetAutoDownloadUpdates(auto_dl));
        }
        let mut pre = config.update_include_prereleases;
        if ui.checkbox(&mut pre, tr(lang, "update.include_prereleases")).changed() {
            actions.push(UiAction::SetUpdateIncludePrereleases(pre));
        }

        match &update_state {
            UpdateState::Available(_) => {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(primary_button(tr(lang, "update.download_install"), palette.accent))
                        .clicked()
                    {
                        actions.push(UiAction::DownloadUpdate);
                    }
                    if ui.button(tr(lang, "update.view_details")).clicked() {
                        actions.push(UiAction::OpenUpdateModal);
                    }
                });
            }
            UpdateState::Downloading { downloaded_bytes, total_bytes, .. } => {
                ui.add_space(6.0);
                let frac = total_bytes
                    .filter(|&t| t > 0)
                    .map(|t| (*downloaded_bytes as f32 / t as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.add(egui::ProgressBar::new(frac).desired_width(220.0).show_percentage());
                    if ui.button(tr(lang, "modal.cancel")).clicked() {
                        actions.push(UiAction::CancelUpdateDownload);
                    }
                });
            }
            UpdateState::ReadyToInstall { .. } => {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(primary_button(tr(lang, "update.restart_apply"), palette.success))
                        .clicked()
                    {
                        actions.push(UiAction::InstallAndRestartUpdate);
                    }
                    if ui.button(tr(lang, "update.view_details")).clicked() {
                        actions.push(UiAction::OpenUpdateModal);
                    }
                });
            }
            _ => {}
        }
    });
}

fn render_update_modal(
    ctx: &egui::Context,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let state = shared_state(ctx)
        .lock()
        .map(|s| s.update_state.clone())
        .unwrap_or_default();

    let mut open = true;
    egui::Window::new(tr(lang, "update.modal_title"))
        .id(Id::new("velofm_modal_updater"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .resizable(true)
        .collapsible(false)
        .open(&mut open)
        .default_size(Vec2::new(560.0, 440.0))
        .min_size(Vec2::new(460.0, 320.0))
        .frame(modal_frame(ctx, palette))
        .show(ctx, |ui| {
            let release_opt = match &state {
                UpdateState::Available(r)
                | UpdateState::Downloading { release: r, .. }
                | UpdateState::Verifying { release: r }
                | UpdateState::ReadyToInstall { release: r, .. } => Some(r),
                _ => None,
            };

            if let Some(release) = release_opt {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr_fmt(
                            lang,
                            "update.version_arrow",
                            &[
                                ("current", env!("CARGO_PKG_VERSION")),
                                ("next", &release.version),
                            ],
                        ))
                        .size(18.0)
                        .strong()
                        .color(palette.accent),
                    );
                    if release.prerelease {
                        egui::Frame::new()
                            .fill(palette.bg_secondary)
                            .stroke(Stroke::new(1.0_f32, palette.warning))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(tr(lang, "update.prerelease_tag"))
                                        .small()
                                        .strong()
                                        .color(palette.warning),
                                );
                            });
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            tr(lang, "update.published_at"),
                            format_release_date(&release.published_at)
                        ))
                        .small()
                        .color(palette.text_secondary),
                    );
                    ui.separator();
                    let size_lbl = release
                        .asset_size
                        .map(format_bytes)
                        .unwrap_or_else(|| "—".to_string());
                    ui.label(
                        RichText::new(format!(
                            "{}: {} ({size_lbl})",
                            tr(lang, "update.asset_label"),
                            release.asset_name
                        ))
                        .small()
                        .color(palette.text_secondary),
                    );
                });

                ui.add_space(4.0);
                match &state {
                    UpdateState::ReadyToInstall {
                        verified_sha256: Some(hex),
                        ..
                    } => {
                        let short = &hex[..16.min(hex.len())];
                        ui.label(
                            RichText::new(format!(
                                "{} ({short}...)",
                                tr(lang, "update.sha256_verified")
                            ))
                            .small()
                            .strong()
                            .color(palette.success),
                        );
                    }
                    UpdateState::ReadyToInstall {
                        verified_sha256: None,
                        ..
                    } => {
                        ui.label(
                            RichText::new(tr(lang, "update.sha256_missing"))
                                .small()
                                .color(palette.text_secondary),
                        );
                    }
                    _ => {
                        if let Some(hex) = &release.expected_sha256 {
                            let short = &hex[..16.min(hex.len())];
                            ui.label(
                                RichText::new(format!(
                                    "{} ({short}...)",
                                    tr(lang, "update.sha256_available")
                                ))
                                .small()
                                .color(palette.success),
                            );
                        } else {
                            ui.label(
                                RichText::new(tr(lang, "update.sha256_missing"))
                                    .small()
                                    .color(palette.text_muted),
                            );
                        }
                    }
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr(lang, "update.release_notes"))
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);

                let notes = if release.body.trim().is_empty() {
                    tr(lang, "update.no_notes")
                } else {
                    release.body.trim()
                };
                let notes_h = (ui.available_height() - 108.0).clamp(130.0, 260.0);
                card_frame(palette).show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("velofm_updater_notes_scroll")
                        .max_height(notes_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(RichText::new(notes).color(palette.text_secondary));
                        });
                });

                ui.add_space(8.0);
                match &state {
                    UpdateState::Downloading {
                        downloaded_bytes,
                        total_bytes,
                        ..
                    } => {
                        let frac = total_bytes
                            .filter(|&t| t > 0)
                            .map(|t| (*downloaded_bytes as f32 / t as f32).clamp(0.0, 1.0))
                            .unwrap_or(0.0);
                        let dl_mb = *downloaded_bytes as f64 / (1024.0 * 1024.0);
                        let tot_s = total_bytes
                            .map(|t| format!("{:.2} MB", t as f64 / (1024.0 * 1024.0)))
                            .unwrap_or_else(|| "?".to_string());
                        let pct = (frac * 100.0).clamp(0.0, 100.0);
                        ui.label(
                            RichText::new(format!("{dl_mb:.2} / {tot_s} ({pct:.0}%)"))
                                .small()
                                .monospace()
                                .color(palette.text_primary),
                        );
                        ui.add(egui::ProgressBar::new(frac).show_percentage());
                    }
                    UpdateState::Verifying { .. } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(tr(lang, "update.verifying")).color(palette.warning),
                            );
                        });
                    }
                    _ => {}
                }

                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr(lang, "update.open_github")).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(&release.html_url));
                    }
                    if matches!(state, UpdateState::Available(_))
                        && ui.button(tr(lang, "update.skip_version")).clicked()
                    {
                        actions.push(UiAction::SkipUpdateVersion(release.version.clone()));
                    }

                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        match &state {
                            UpdateState::Available(_)
                                if ui
                                    .add(primary_button(
                                        tr(lang, "update.download_install"),
                                        palette.accent,
                                    ))
                                    .clicked() =>
                            {
                                actions.push(UiAction::DownloadUpdate);
                            }
                            UpdateState::Downloading { .. }
                                if ui.button(tr(lang, "modal.cancel")).clicked() =>
                            {
                                actions.push(UiAction::CancelUpdateDownload);
                            }
                            UpdateState::ReadyToInstall { .. }
                                if ui
                                    .add(primary_button(
                                        tr(lang, "update.restart_apply"),
                                        palette.success,
                                    ))
                                    .clicked() =>
                            {
                                actions.push(UiAction::InstallAndRestartUpdate);
                            }
                            _ => {}
                        }
                        if ui.button(tr(lang, "modal.close")).clicked() {
                            *close_now = true;
                        }
                    });
                });
            } else {
                ui.add_space(12.0);
                match &state {
                    UpdateState::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr(lang, "update.checking"));
                        });
                    }
                    UpdateState::UpToDate { .. } | UpdateState::Idle => {
                        ui.label(
                            RichText::new(tr_fmt(
                                lang,
                                "update.up_to_date_ver",
                                &[("version", env!("CARGO_PKG_VERSION"))],
                            ))
                            .strong()
                            .color(palette.success),
                        );
                    }
                    UpdateState::Error(err) => {
                        ui.label(RichText::new(err).color(palette.error));
                    }
                    _ => {}
                }
                ui.add_space(12.0);
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(tr(lang, "modal.close")).clicked() {
                        *close_now = true;
                    }
                    if !matches!(state, UpdateState::Checking)
                        && ui.button(tr(lang, "update.check_now")).clicked()
                    {
                        actions.push(UiAction::CheckForUpdates { manual: true });
                    }
                });
            }
        });

    if !open {
        *close_now = true;
    }
}
