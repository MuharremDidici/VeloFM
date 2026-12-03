use crate::model::{
    config_path, format_bytes, shortcuts_registry, tr, tr_fmt, AggregateProperties, AppConfig,
    AutoFolderSizeMode, BackspaceAction, ClickMode, ConflictAction, ConflictPolicy, DateFormat,
    DetailsColumn, DragDropPolicy, DriveKind, EntryKind, FileAttributes, FileEntry, FileHashes,
    Language, RecycleItem, RemoteProtocol, SavedNetworkLocation, SettingsSection, ShortcutCategory,
    SortColumn, SortDirection, StartupMode, SystemIntegrationStatus, TagColor, TerminalApp,
    ThemeKind, TransferConflict, TransferJob, TransferState, UiDensity, UiStyle, UndoAction,
    UpdateState, ViewMode,
};
use crate::tools::preview::{available_syntax_themes, is_syntax_assets_ready, warm_syntax_assets};
use crate::ui::icons::{
    paint_copy_icon, paint_entry_icon, paint_folder_icon, paint_linux_icon, paint_nav_icon,
    paint_network_icon, paint_search_icon, paint_server_icon, paint_settings_icon,
    paint_transfer_icon, paint_trash_icon, paint_update_icon, NavIconKind,
};
use crate::ui::theme::ThemePalette;
use crate::ui::widgets::{
    attribute_toggle_card, full_width_card, modal_footer_bar, modal_hero_header, modern_button,
    modern_button_small, modern_text_edit, segmented_control, tag_pill_chip, toggle_switch,
    toggle_switch_only, ButtonVariant,
};
use crate::ui::{
    shared_state, ActiveModal, NetworkHubState, NetworkHubTab, UiAction, UiContextSnapshot,
};
use chrono::{DateTime, Local, Utc};
use egui::{
    Align, Color32, CornerRadius, Id, Key, Margin, Pos2, Rect, RichText, ScrollArea, Stroke, Ui,
    Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

const UNDO_REDO_SNAPSHOT_ID: &str = "velofm_undo_redo_snapshot";

const ACCENT_PRESETS: [([u8; 3], &str); 14] = [
    ([0x4C, 0x8D, 0xFF], "#4C8DFF"), // Cobalt Blue
    ([0x7C, 0x6C, 0xFF], "#7C6CFF"), // Indigo Violet
    ([0x89, 0xB4, 0xFA], "#89B4FA"), // Mocha Sapphire
    ([0x39, 0xC5, 0xCF], "#39C5CF"), // Cyber Cyan
    ([0x10, 0xB9, 0x81], "#10B981"), // Emerald
    ([0x3F, 0xB9, 0x50], "#3FB950"), // Mint Green
    ([0x98, 0x97, 0x1A], "#98971A"), // Gruvbox Olive
    ([0xD2, 0x99, 0x22], "#D29922"), // Warm Amber
    ([0xFF, 0x9E, 0x64], "#FF9E64"), // Tokyo Peach
    ([0xF8, 0x51, 0x49], "#F85149"), // Crimson Red
    ([0xEB, 0x6F, 0x92], "#EB6F92"), // Rose Love
    ([0xFF, 0x79, 0xC6], "#FF79C6"), // Dracula Magenta
    ([0xCB, 0xA6, 0xF7], "#CBA6F7"), // Mauve Purple
    ([0x88, 0xC0, 0xD0], "#88C0D0"), // Frost Ice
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

fn modern_modal_frame(ctx: &egui::Context, palette: &ThemePalette) -> egui::Frame {
    egui::Frame::window(&ctx.style())
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.0_f32, with_alpha(palette.border, 165)))
        .corner_radius(CornerRadius::same(palette.modal_radius()))
        .inner_margin(Margin::ZERO)
}

fn card_frame(palette: &ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.bg_secondary)
        .stroke(palette.card_stroke())
        .corner_radius(CornerRadius::same(palette.card_radius()))
        .inner_margin(Margin::same(14))
}

fn subcard_frame(palette: &ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.bg_secondary)
        .stroke(palette.card_stroke())
        .corner_radius(CornerRadius::same(palette.card_radius().min(10)))
        .inner_margin(Margin::same(10))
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
        ActiveModal::NetworkHub => {
            render_network_hub_modal(ctx, config, snap, &mut actions, &mut close_now);
        }
        ActiveModal::RemoteBrowser => {
            render_remote_browser_modal(ctx, snap, &mut actions, &mut close_now);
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
    let modal_w = 580.0_f32.min((screen.width() - 32.0).max(400.0));
    let target_h: f32 = if entry.is_dir() { 590.0 } else { 680.0 };
    let modal_h = target_h.min((screen.height() - 32.0).max(380.0));
    let scroll_max_h = (modal_h - 156.0).max(200.0);
    let mut open = true;

    if rename_input.is_empty() && !entry.name.is_empty() {
        *rename_input = entry.name.clone();
    }

    let kind_lbl = match entry.kind {
        EntryKind::Directory => tr(lang, "kind.folder"),
        EntryKind::File => tr(lang, "kind.file"),
        EntryKind::SymlinkFile | EntryKind::SymlinkDir => tr(lang, "kind.symlink"),
    };

    egui::Window::new(format!("{} — {}", tr(lang, "action.properties"), entry.name))
        .id(Id::new("velofm_modal_properties"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                &entry.name,
                Some(&format!("{} • {}", tr(lang, "action.properties"), kind_lbl)),
                |painter, r, _col| {
                    paint_entry_icon(painter, r, entry, palette);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.set_min_height(scroll_max_h);
                    ScrollArea::vertical()
                        .id_salt("velofm_props_scroll")
                        .max_height(scroll_max_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 10.0;

                            // 1. Identity & Location Card
                            full_width_card(ui, Some(tr(lang, "col.name")), palette, |ui| {
                                let trimmed = rename_input.trim().to_string();
                                let can_rename = !trimmed.is_empty() && trimmed != entry.name;
                                let btn_w = 138.0_f32;
                                let input_w = (ui.available_width() - btn_w - 10.0).max(160.0);
                                let mut submit_rename = false;

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    let edit_resp = modern_text_edit(
                                        ui,
                                        rename_input,
                                        tr(lang, "col.name"),
                                        input_w,
                                        false,
                                        palette,
                                    );
                                    if edit_resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        submit_rename = true;
                                    }
                                    if modern_button(
                                        ui,
                                        tr(lang, "action.rename"),
                                        ButtonVariant::Primary,
                                        can_rename,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        submit_rename = true;
                                    }
                                });
                                if submit_rename && can_rename {
                                    actions.push(UiAction::RenameItem {
                                        from: entry.path.clone(),
                                        new_name: trimmed,
                                    });
                                }

                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(tr(lang, "props.location"))
                                        .small()
                                        .strong()
                                        .color(palette.text_secondary),
                                );
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    let p = entry.path.display().to_string();
                                    let btn_reserve = 112.0;
                                    ui.allocate_ui(
                                        Vec2::new((ui.available_width() - btn_reserve).max(120.0), 18.0),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&p)
                                                        .small()
                                                        .monospace()
                                                        .color(palette.text_primary),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(&p);
                                        },
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if modern_button_small(
                                                ui,
                                                tr(lang, "action.copy_path"),
                                                ButtonVariant::SubtleAccent,
                                                true,
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                ui.ctx().copy_text(p);
                                                actions.push(UiAction::CopyPathText(vec![
                                                    entry.path.clone(),
                                                ]));
                                            }
                                        },
                                    );
                                });

                                if let Some(target) = symlink_target {
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(tr(lang, "props.symlink_target"))
                                            .small()
                                            .strong()
                                            .color(palette.text_secondary),
                                    );
                                    ui.horizontal(|ui| {
                                        let t = target.display().to_string();
                                        ui.allocate_ui(
                                            Vec2::new((ui.available_width() - 78.0).max(120.0), 18.0),
                                            |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&t)
                                                            .small()
                                                            .monospace()
                                                            .color(palette.info),
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(&t);
                                            },
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if modern_button_small(
                                                    ui,
                                                    tr(lang, "action.copy"),
                                                    ButtonVariant::Ghost,
                                                    true,
                                                    palette,
                                                )
                                                .clicked()
                                                {
                                                    ui.ctx().copy_text(t);
                                                }
                                            },
                                        );
                                    });
                                }
                            });

                            // 2. Bento 3-Column Metrics Strip
                            ui.columns(3, |cols| {
                                let tile_frame = egui::Frame::new()
                                    .fill(palette.bg_secondary)
                                    .stroke(palette.card_stroke())
                                    .corner_radius(CornerRadius::same(palette.card_radius()))
                                    .inner_margin(Margin::same(11));

                                tile_frame.show(&mut cols[0], |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(64.0);
                                    ui.label(
                                        RichText::new(tr(lang, "props.size"))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(4.0);
                                    if entry.is_dir() {
                                        if computing_dir_size {
                                            ui.spinner();
                                        } else if let Some((bytes, files, dirs)) = dir_stats {
                                            ui.label(
                                                RichText::new(format_bytes(bytes))
                                                    .size(14.0)
                                                    .strong()
                                                    .color(palette.text_primary),
                                            );
                                            let files_s = files.to_string();
                                            let dirs_s = dirs.to_string();
                                            let counts = tr_fmt(
                                                lang,
                                                "props.files_dirs_count",
                                                &[("files", &files_s), ("dirs", &dirs_s)],
                                            );
                                            ui.label(
                                                RichText::new(counts)
                                                    .small()
                                                    .color(palette.text_secondary),
                                            );
                                        } else if modern_button_small(
                                            ui,
                                            tr(lang, "action.compute_folder_size"),
                                            ButtonVariant::SubtleAccent,
                                            true,
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            actions.push(UiAction::ComputeDirSize(
                                                entry.path.clone(),
                                            ));
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(format_bytes(entry.size))
                                                .size(14.0)
                                                .strong()
                                                .color(palette.text_primary),
                                        );
                                        ui.label(
                                            RichText::new(format!("{} B", entry.size))
                                                .small()
                                                .color(palette.text_secondary),
                                        );
                                    }
                                });

                                tile_frame.show(&mut cols[1], |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(64.0);
                                    ui.label(
                                        RichText::new(tr(lang, "props.created"))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format_local_datetime(entry.created))
                                            .size(12.5)
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                });

                                tile_frame.show(&mut cols[2], |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.set_min_height(64.0);
                                    ui.label(
                                        RichText::new(tr(lang, "props.modified"))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format_local_datetime(entry.modified))
                                            .size(12.5)
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                });
                            });

                            // 3. Color Tag Picker
                            full_width_card(ui, Some(tr(lang, "props.tag")), palette, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                    let active_tag =
                                        snap.tags.get(&entry.path).copied().or(entry.tag);
                                    for tag in TagColor::ALL {
                                        let col = ThemePalette::tag_color(tag);
                                        let selected = active_tag == Some(tag);
                                        if tag_pill_chip(
                                            ui,
                                            col,
                                            tr(lang, tag.i18n_key()),
                                            selected,
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            entry.tag = Some(tag);
                                            actions.push(UiAction::SetTag {
                                                path: entry.path.clone(),
                                                tag: Some(tag),
                                            });
                                        }
                                    }
                                    if active_tag.is_some()
                                        && modern_button_small(
                                            ui,
                                            tr(lang, "tag.clear"),
                                            ButtonVariant::Ghost,
                                            true,
                                            palette,
                                        )
                                        .clicked()
                                    {
                                        entry.tag = None;
                                        actions.push(UiAction::SetTag {
                                            path: entry.path.clone(),
                                            tag: None,
                                        });
                                    }
                                });
                            });

                            // 4. Windows Attributes (readable toggle cards)
                            full_width_card(
                                ui,
                                Some(tr(lang, "props.attributes")),
                                palette,
                                |ui| {
                                    let mut ro =
                                        entry.attributes.contains(FileAttributes::READONLY);
                                    let mut hid =
                                        entry.attributes.contains(FileAttributes::HIDDEN);
                                    let mut sys =
                                        entry.attributes.contains(FileAttributes::SYSTEM);
                                    let mut arch =
                                        entry.attributes.contains(FileAttributes::ARCHIVE);
                                    let mut changed = false;

                                    ui.columns(2, |cols| {
                                        if attribute_toggle_card(
                                            &mut cols[0],
                                            &mut ro,
                                            "R",
                                            tr(lang, "props.attr.readonly"),
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            entry.attributes.set(FileAttributes::READONLY, ro);
                                            changed = true;
                                        }
                                        if attribute_toggle_card(
                                            &mut cols[1],
                                            &mut hid,
                                            "H",
                                            tr(lang, "props.attr.hidden"),
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            entry.attributes.set(FileAttributes::HIDDEN, hid);
                                            changed = true;
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.columns(2, |cols| {
                                        if attribute_toggle_card(
                                            &mut cols[0],
                                            &mut sys,
                                            "S",
                                            tr(lang, "props.attr.system"),
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            entry.attributes.set(FileAttributes::SYSTEM, sys);
                                            changed = true;
                                        }
                                        if attribute_toggle_card(
                                            &mut cols[1],
                                            &mut arch,
                                            "A",
                                            tr(lang, "props.attr.archive"),
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            entry.attributes.set(FileAttributes::ARCHIVE, arch);
                                            changed = true;
                                        }
                                    });

                                    if changed {
                                        *attributes_error = None;
                                        actions.push(UiAction::SetFileAttributes {
                                            path: entry.path.clone(),
                                            attributes: entry.attributes,
                                        });
                                    }

                                    if let Some(err) = attributes_error.as_deref() {
                                        ui.add_space(6.0);
                                        egui::Frame::new()
                                            .fill(with_alpha(palette.error, 28))
                                            .stroke(Stroke::new(1.0_f32, palette.error))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(err)
                                                        .small()
                                                        .color(palette.error),
                                                );
                                            });
                                    }
                                },
                            );

                            // 5. Checksums & Paste-to-Verify
                            if !entry.is_dir() {
                                full_width_card(
                                    ui,
                                    Some(tr(lang, "tool.hashes")),
                                    palette,
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            if computing_hashes {
                                                ui.spinner();
                                            } else if modern_button_small(
                                                ui,
                                                tr(lang, "props.compute_hashes"),
                                                ButtonVariant::SubtleAccent,
                                                true,
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                actions.push(UiAction::ComputeHashes(
                                                    entry.path.clone(),
                                                ));
                                            }
                                        });

                                        if let Some(h) = hashes {
                                            ui.add_space(6.0);
                                            render_hash_row(ui, "BLAKE3", &h.blake3, palette, lang);
                                            render_hash_row(
                                                ui,
                                                "SHA-256",
                                                &h.sha256,
                                                palette,
                                                lang,
                                            );
                                            render_hash_row(ui, "CRC32", &h.crc32, palette, lang);
                                        }

                                        ui.add_space(6.0);
                                        modern_text_edit(
                                            ui,
                                            verify_hash_input,
                                            tr(lang, "props.verify_hash_placeholder"),
                                            f32::INFINITY,
                                            false,
                                            palette,
                                        );

                                        let candidate = verify_hash_input.trim();
                                        if !candidate.is_empty() {
                                            if let Some(h) = hashes {
                                                let matched_algo =
                                                    if candidate.eq_ignore_ascii_case(&h.blake3) {
                                                        Some("BLAKE3")
                                                    } else if candidate
                                                        .eq_ignore_ascii_case(&h.sha256)
                                                    {
                                                        Some("SHA-256")
                                                    } else if candidate
                                                        .eq_ignore_ascii_case(&h.crc32)
                                                    {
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
                                    },
                                );
                            }
                        });
                });

            modal_footer_bar(
                ui,
                palette,
                |ui| {
                    if modern_button(
                        ui,
                        &format!("{} (Windows)", tr(lang, "action.properties")),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::OpenNativeProperties(entry.path.clone()));
                    }
                },
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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
        ui.allocate_ui(
            Vec2::new((ui.available_width() - 78.0).max(120.0), 18.0),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(digest)
                            .small()
                            .monospace()
                            .color(palette.text_secondary),
                    )
                    .truncate(),
                )
                .on_hover_text(digest);
            },
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if modern_button_small(
                ui,
                tr(lang, "action.copy"),
                ButtonVariant::Ghost,
                true,
                palette,
            )
            .clicked()
            {
                ui.ctx().copy_text(digest.to_string());
            }
        });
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

    let screen = ctx.screen_rect();
    let modal_w = 520.0_f32.min((screen.width() - 32.0).max(380.0));
    let modal_h = 440.0_f32.min((screen.height() - 40.0).max(320.0));
    let scroll_max_h = (modal_h - 240.0).max(130.0);

    egui::Window::new(tr(lang, "props.multi_title"))
        .id(Id::new("velofm_modal_properties_multi"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            let total_cnt_s = agg.total_count.to_string();
            let sub = tr_fmt(lang, "props.selected_count", &[("count", &total_cnt_s)]);
            modal_hero_header(
                ui,
                tr(lang, "props.multi_title"),
                Some(&sub),
                |painter, r, col| {
                    paint_copy_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    full_width_card(ui, None, palette, |ui| {
                        let files_s = agg.file_count.to_string();
                        let dirs_s = agg.dir_count.to_string();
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
                    full_width_card(ui, None, palette, |ui| {
                        ScrollArea::vertical()
                            .max_height(scroll_max_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                for path in &agg.paths {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(path.display().to_string())
                                                .small()
                                                .monospace()
                                                .color(palette.text_primary),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                    });
                });

            modal_footer_bar(
                ui,
                palette,
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "action.copy_path"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        let joined = agg
                            .paths
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join("\r\n");
                        ui.ctx().copy_text(joined);
                        actions.push(UiAction::CopyPathText(agg.paths.clone()));
                    }
                },
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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
    let modal_w = 480.0_f32;
    let list_h = (paths.len() as f32 * 20.0 + 18.0).clamp(58.0, 155.0);
    let modal_h = (225.0 + list_h).min((ctx.screen_rect().height() - 48.0).max(260.0));

    egui::Window::new(tr(lang, "modal.delete_title"))
        .id(Id::new("velofm_modal_confirm_delete"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            let cnt = paths.len().to_string();
            let sub = tr_fmt(lang, "props.selected_count", &[("count", &cnt)]);
            modal_hero_header(
                ui,
                tr(lang, "modal.delete_title"),
                Some(&sub),
                |painter, r, col| {
                    let c = if permanent { palette.error } else { col };
                    paint_trash_icon(painter, r, c);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    let msg = if permanent {
                        tr(lang, "modal.delete_perm_msg")
                    } else {
                        tr(lang, "modal.delete_trash_msg")
                    };
                    ui.label(
                        RichText::new(msg).strong().color(if permanent {
                            palette.error
                        } else {
                            palette.warning
                        }),
                    );
                    ui.add_space(8.0);

                    full_width_card(ui, None, palette, |ui| {
                        ScrollArea::vertical()
                            .max_height(155.0)
                            .auto_shrink([false, true])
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
                });

            let enter_confirm = ctx.input(|i| i.key_pressed(Key::Enter));
            let confirm_label = format!(
                "{} (Enter)",
                if permanent {
                    tr(lang, "action.delete_perm")
                } else {
                    tr(lang, "action.delete")
                }
            );

            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        &confirm_label,
                        ButtonVariant::Danger,
                        true,
                        palette,
                    )
                    .clicked()
                        || enter_confirm
                    {
                        actions.push(UiAction::ConfirmDelete {
                            paths: paths.to_vec(),
                            permanent,
                        });
                        *close_now = true;
                    }
                    if modern_button(
                        ui,
                        &format!("{} (Esc)", tr(lang, "modal.cancel")),
                        ButtonVariant::Ghost,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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
    let modal_w = 440.0_f32;
    let modal_h = if context_path.is_some() { 248.0 } else { 232.0 };

    egui::Window::new(title)
        .id(Id::new(id_salt))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                title,
                context_path,
                |painter, r, col| {
                    paint_folder_icon(painter, r, col, palette.border);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.label(RichText::new(prompt_label).color(palette.text_secondary));
                    ui.add_space(6.0);

                    let focus_init_id = Id::new((id_salt, "focus_init"));
                    let resp = modern_text_edit(ui, value, "", f32::INFINITY, false, palette);
                    let did_init = ctx.data(|d| d.get_temp::<bool>(focus_init_id)).unwrap_or(false);
                    if !did_init {
                        resp.request_focus();
                        ctx.data_mut(|d| d.insert_temp(focus_init_id, true));
                    }
                    if (resp.lost_focus() || resp.has_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        submit = true;
                    }
                });

            let valid = !value.trim().is_empty();
            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(ui, confirm_label, ButtonVariant::Primary, valid, palette)
                        .clicked()
                    {
                        submit = true;
                    }
                    if modern_button(
                        ui,
                        tr(lang, "modal.cancel"),
                        ButtonVariant::Ghost,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
        });

    if submit && !value.trim().is_empty() {
        ctx.data_mut(|d| d.remove_temp::<bool>(Id::new((id_salt, "focus_init"))));
        on_submit(value.trim().to_string());
        *close_now = true;
    } else if !open || *close_now {
        ctx.data_mut(|d| d.remove_temp::<bool>(Id::new((id_salt, "focus_init"))));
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

    let modal_w = 480.0_f32;
    egui::Window::new(tr(lang, "archive.create_title"))
        .id(Id::new("velofm_modal_create_archive"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .default_width(modal_w)
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            let cnt_s = sources.len().to_string();
            let sub = tr_fmt(lang, "props.selected_count", &[("count", &cnt_s)]);
            modal_hero_header(
                ui,
                tr(lang, "archive.create_title"),
                Some(&sub),
                |painter, r, col| {
                    paint_folder_icon(painter, r, col, palette.border);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    full_width_card(ui, None, palette, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr(lang, "props.location"),
                                    dest_dir.display()
                                ))
                                .small()
                                .monospace()
                                .color(palette.text_secondary),
                            )
                            .truncate(),
                        );
                    });

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(tr(lang, "archive.filename_prompt"))
                            .small()
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(4.0);
                    let focus_init_id = Id::new("velofm_create_archive_focus_init");
                    let resp = modern_text_edit(
                        ui,
                        filename,
                        "archive.zip",
                        (modal_w - 36.0).max(200.0),
                        false,
                        palette,
                    );
                    let did_init = ctx.data(|d| d.get_temp::<bool>(focus_init_id)).unwrap_or(false);
                    if !did_init {
                        resp.request_focus();
                        ctx.data_mut(|d| d.insert_temp(focus_init_id, true));
                    }
                    if (resp.lost_focus() || resp.has_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        submit = true;
                    }
                });

            let valid = !filename.trim().is_empty();
            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "archive.create"),
                        ButtonVariant::Primary,
                        valid,
                        palette,
                    )
                    .clicked()
                    {
                        submit = true;
                    }
                    if modern_button(
                        ui,
                        tr(lang, "modal.cancel"),
                        ButtonVariant::Ghost,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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
        ctx.data_mut(|d| d.remove_temp::<bool>(Id::new("velofm_create_archive_focus_init")));
        *close_now = true;
    } else if !open || *close_now {
        ctx.data_mut(|d| d.remove_temp::<bool>(Id::new("velofm_create_archive_focus_init")));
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

    let screen = ctx.screen_rect();
    let modal_w = 560.0_f32.min((screen.width() - 32.0).max(380.0));
    let modal_h = 440.0_f32.min((screen.height() - 40.0).max(320.0));
    let scroll_max_h = (modal_h - 170.0).max(160.0);

    egui::Window::new(tr(lang, "undo.history"))
        .id(Id::new("velofm_modal_undo_history"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                tr(lang, "undo.history"),
                None,
                |painter, r, col| {
                    paint_nav_icon(painter, r, NavIconKind::Back, col);
                },
                |ui| {
                    if modern_button_small(
                        ui,
                        &format!("{} ({})", tr(lang, "action.undo"), undo_stack.len()),
                        ButtonVariant::Primary,
                        !undo_stack.is_empty(),
                        palette,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Undo);
                    }
                    if modern_button_small(
                        ui,
                        &format!("{} ({})", tr(lang, "action.redo"), redo_stack.len()),
                        ButtonVariant::Secondary,
                        !redo_stack.is_empty(),
                        palette,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::Redo);
                    }
                },
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.set_min_height(scroll_max_h);
                    if undo_stack.is_empty() && redo_stack.is_empty() {
                        ui.add_space(40.0);
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "undo.empty")).color(palette.text_muted),
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .max_height(scroll_max_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if !undo_stack.is_empty() {
                                    ui.label(
                                        RichText::new(tr(lang, "action.undo"))
                                            .strong()
                                            .color(palette.accent),
                                    );
                                    ui.add_space(4.0);
                                    for act in undo_stack.iter().rev() {
                                        let (kind, detail) = format_undo_entry(lang, act);
                                        full_width_card(ui, None, palette, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(kind)
                                                        .small()
                                                        .strong()
                                                        .color(palette.info),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(detail)
                                                            .small()
                                                            .monospace()
                                                            .color(palette.text_primary),
                                                    )
                                                    .truncate(),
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
                                        full_width_card(ui, None, palette, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(kind)
                                                        .small()
                                                        .strong()
                                                        .color(palette.warning),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(detail)
                                                            .small()
                                                            .monospace()
                                                            .color(palette.text_secondary),
                                                    )
                                                    .truncate(),
                                                );
                                            });
                                        });
                                        ui.add_space(4.0);
                                    }
                                }
                            });
                    }
                });

            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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

    let modal_w = 450.0_f32;
    egui::Window::new(tr(lang, "settings.reset_all"))
        .id(Id::new("velofm_modal_confirm_reset_settings"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .default_width(modal_w)
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                tr(lang, "settings.reset_all"),
                None,
                |painter, r, col| {
                    paint_settings_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.label(
                        RichText::new(tr(lang, "settings.reset_confirm"))
                            .strong()
                            .color(palette.warning),
                    );
                });

            let enter_confirm = ctx.input(|i| i.key_pressed(Key::Enter));
            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.confirm"),
                        ButtonVariant::Danger,
                        true,
                        palette,
                    )
                    .clicked()
                        || enter_confirm
                    {
                        actions.push(UiAction::ResetConfig);
                        *close_now = true;
                    }
                    if modern_button(
                        ui,
                        tr(lang, "modal.cancel"),
                        ButtonVariant::Ghost,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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

    let modal_w = 560.0_f32;
    let cnt_s = remaining_pending.to_string();
    let sub = if remaining_pending > 0 {
        Some(tr_fmt(lang, "conflict.pending_count", &[("count", &cnt_s)]))
    } else {
        None
    };

    egui::Window::new(tr(lang, "conflict.title"))
        .id(Id::new("velofm_modal_conflict"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .default_width(modal_w)
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                tr(lang, "conflict.title"),
                sub.as_deref(),
                |painter, r, col| {
                    paint_transfer_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.label(
                        RichText::new(tr(lang, "conflict.message"))
                            .strong()
                            .color(palette.warning),
                    );
                    ui.add_space(8.0);

                    full_width_card(ui, None, palette, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr(lang, "conflict.source"),
                                    conflict.source_path.display()
                                ))
                                .small()
                                .monospace(),
                            )
                            .truncate(),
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
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr(lang, "conflict.destination"),
                                    conflict.dest_path.display()
                                ))
                                .small()
                                .monospace(),
                            )
                            .truncate(),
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
                    toggle_switch(ui, apply_to_all, tr(lang, "conflict.apply_all"), palette);
                });

            let mut picked_left: Option<ConflictAction> = None;
            let mut picked_right: Option<ConflictAction> = None;
            modal_footer_bar(
                ui,
                palette,
                |ui| {
                    if modern_button_small(
                        ui,
                        tr(lang, "conflict.overwrite"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        picked_left = Some(ConflictAction::Overwrite);
                    }
                    if modern_button_small(
                        ui,
                        tr(lang, "conflict.skip"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        picked_left = Some(ConflictAction::Skip);
                    }
                    if modern_button_small(
                        ui,
                        tr(lang, "conflict.rename_auto"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        picked_left = Some(ConflictAction::RenameAuto);
                    }
                    if modern_button_small(
                        ui,
                        tr(lang, "settings.conflict.overwrite_newer"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        picked_left = Some(
                            match (conflict.source_modified, conflict.dest_modified) {
                                (Some(src), Some(dst)) if src > dst => ConflictAction::Overwrite,
                                _ => ConflictAction::Skip,
                            },
                        );
                    }
                },
                |ui| {
                    if modern_button_small(
                        ui,
                        tr(lang, "modal.cancel"),
                        ButtonVariant::Danger,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        picked_right = Some(ConflictAction::Cancel);
                    }
                },
            );
            if let Some(action) = picked_left.or(picked_right) {
                actions.push(UiAction::ResolveConflict {
                    conflict_id: conflict.conflict_id,
                    action,
                    apply_to_all: *apply_to_all,
                });
                *close_now = true;
            }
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
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .default_width(400.0)
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(400.0);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                        paint_transfer_icon(ui.painter(), ir, palette.accent);
                        let active_s = active_count.to_string();
                        ui.label(
                            RichText::new(format!(
                                "{} • {}",
                                tr_fmt(lang, "transfer.active_count", &[("count", &active_s)]),
                                transfers.len()
                            ))
                            .strong()
                            .color(palette.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if modern_button_small(ui, "×", ButtonVariant::Ghost, true, palette).clicked() {
                                open = false;
                            }
                            if modern_button_small(
                                ui,
                                if collapsed { "+" } else { "–" },
                                ButtonVariant::Ghost,
                                true,
                                palette,
                            )
                            .clicked()
                            {
                                collapsed = !collapsed;
                                ctx.data_mut(|d| d.insert_temp(collapsed_id, collapsed));
                            }
                            if has_completed
                                && modern_button_small(
                                    ui,
                                    tr(lang, "transfer.clear_completed"),
                                    ButtonVariant::Secondary,
                                    true,
                                    palette,
                                )
                                .clicked()
                            {
                                actions.push(UiAction::ClearCompletedTransfers);
                            }
                        });
                    });

                    if collapsed {
                        return;
                    }
                    ui.add_space(6.0);
                    if transfers.is_empty() {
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
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&job.current_item)
                                                    .small()
                                                    .color(palette.text_secondary),
                                            )
                                            .truncate(),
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
                                                if modern_button_small(
                                                    ui,
                                                    tr(lang, "transfer.cancel"),
                                                    ButtonVariant::Danger,
                                                    true,
                                                    palette,
                                                )
                                                .clicked()
                                                {
                                                    actions.push(UiAction::CancelTransfer(job.id));
                                                }
                                                if job.state == TransferState::Paused {
                                                    if modern_button_small(
                                                        ui,
                                                        tr(lang, "transfer.resume"),
                                                        ButtonVariant::Primary,
                                                        true,
                                                        palette,
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::ResumeTransfer(job.id));
                                                    }
                                                } else if job.state != TransferState::WaitingConflict
                                                    && modern_button_small(
                                                        ui,
                                                        tr(lang, "transfer.pause"),
                                                        ButtonVariant::Secondary,
                                                        true,
                                                        palette,
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::PauseTransfer(job.id));
                                                }
                                            } else if !job.destination.as_os_str().is_empty()
                                                && modern_button_small(
                                                    ui,
                                                    tr(lang, "transfer.open_dest"),
                                                    ButtonVariant::Ghost,
                                                    true,
                                                    palette,
                                                )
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
        840.0_f32.min((screen.width() - 32.0).max(560.0)),
        640.0_f32.min((screen.height() - 32.0).max(420.0)),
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
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(win_size)
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(win_size.x);
            modal_hero_header(
                ui,
                tr(lang, "settings.title"),
                None,
                |painter, r, col| {
                    paint_settings_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );

            let content_height = (win_size.y - 144.0).max(280.0);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width((win_size.x - 28.0).max(480.0));
                    ui.with_layout(egui::Layout::left_to_right(Align::Min), |ui| {
                        // Left Category Rail (~192px)
                        egui::Frame::new()
                            .fill(palette.bg_secondary)
                            .stroke(palette.card_stroke())
                            .corner_radius(CornerRadius::same(palette.card_radius()))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                let inner_rail_h = (content_height - 22.0).max(220.0);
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
                                                let search_w = if search_query.is_empty() {
                                                    172.0
                                                } else {
                                                    142.0
                                                };
                                                modern_text_edit(
                                                    ui,
                                                    &mut search_query,
                                                    tr(lang, "settings.search_placeholder"),
                                                    search_w,
                                                    false,
                                                    palette,
                                                );
                                                if !search_query.is_empty()
                                                    && modern_button_small(
                                                        ui,
                                                        "×",
                                                        ButtonVariant::Ghost,
                                                        true,
                                                        palette,
                                                    )
                                                    .clicked()
                                                {
                                                    search_query.clear();
                                                }
                                            });
                                            ui.add_space(6.0);

                                            for sec in SettingsSection::ALL {
                                                let is_active = active_section == sec
                                                    && search_query.trim().is_empty();
                                                let matches_search = search_query.trim().is_empty()
                                                    || section_matches_query(
                                                        lang,
                                                        sec,
                                                        &search_query,
                                                    );
                                                let label = tr(lang, sec.i18n_key());

                                                let row_bg = if is_active {
                                                    with_alpha(palette.accent, 34)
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
                                                    Vec2::new(172.0, 28.0),
                                                    egui::Sense::click(),
                                                );
                                                if resp.hovered() {
                                                    ui.ctx().set_cursor_icon(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                }
                                                let rr = CornerRadius::same(palette.btn_radius());
                                                if resp.hovered() && !is_active {
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        rr,
                                                        palette.bg_hover,
                                                    );
                                                } else if is_active {
                                                    ui.painter().rect_filled(rect, rr, row_bg);
                                                    let bar = egui::Rect::from_min_size(
                                                        rect.min + egui::vec2(3.0, 5.0),
                                                        Vec2::new(3.0, rect.height() - 10.0),
                                                    );
                                                    ui.painter().rect_filled(
                                                        bar,
                                                        CornerRadius::same(2),
                                                        palette.accent,
                                                    );
                                                }
                                                let mut rail_job = egui::text::LayoutJob::single_section(
                                                    label.to_string(),
                                                    egui::TextFormat {
                                                        font_id: egui::TextStyle::Body.resolve(ui.style()),
                                                        color: text_col,
                                                        ..Default::default()
                                                    },
                                                );
                                                rail_job.wrap = egui::text::TextWrapping {
                                                    max_width: (rect.width() - 18.0).max(40.0),
                                                    max_rows: 1,
                                                    break_anywhere: true,
                                                    overflow_character: Some('…'),
                                                };
                                                let rail_galley = ui.painter().layout_job(rail_job);
                                                ui.painter().galley(
                                                    Pos2::new(
                                                        rect.left() + 13.0,
                                                        rect.center().y - rail_galley.size().y * 0.5,
                                                    ),
                                                    rail_galley,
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
                                                        actions.push(
                                                            UiAction::QuerySystemIntegrationStatus,
                                                        );
                                                    }
                                                }
                                            }

                                            ui.add_space(6.0);
                                            ui.separator();
                                            ui.add_space(6.0);

                                            if modern_button_small(
                                                ui,
                                                tr(lang, "settings.export"),
                                                ButtonVariant::Ghost,
                                                true,
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                actions.push(UiAction::ExportConfig(None));
                                            }
                                            if modern_button_small(
                                                ui,
                                                tr(lang, "settings.import"),
                                                ButtonVariant::Ghost,
                                                true,
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                actions.push(UiAction::ImportConfig(None));
                                            }
                                            ui.add_space(2.0);
                                            if modern_button_small(
                                                ui,
                                                tr(lang, "settings.reset_all"),
                                                ButtonVariant::Danger,
                                                true,
                                                palette,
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

                        ui.add_space(10.0);

                        // Right Scrollable Content Area
                        let right_w = ui.available_width().max(320.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, content_height),
                            egui::Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_height(content_height);
                                ScrollArea::vertical()
                                    .id_salt("velofm_settings_content_scroll")
                                    .max_height(content_height)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let needle = search_query.trim().to_ascii_lowercase();
                                        if !needle.is_empty() {
                                            for sec in SettingsSection::ALL {
                                                if section_matches_query(lang, sec, &needle) {
                                                    render_section_header(
                                                        ui, lang, palette, sec, false, actions,
                                                    );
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
                            },
                        );
                    });
                });

            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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

    full_width_card(ui, Some(tr(lang, "lang.label")), palette, |ui| {
        let mut active_lang = config.language;
        let lang_items = [
            (Language::En, Language::En.display_name()),
            (Language::Tr, Language::Tr.display_name()),
        ];
        if segmented_control(ui, &lang_items, &mut active_lang, false, palette) {
            actions.push(UiAction::SetLanguage(active_lang));
        }
    });

    ui.add_space(10.0);

    full_width_card(ui, Some(tr(lang, "settings.startup_mode")), palette, |ui| {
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
        let path_resp =
            modern_text_edit(ui, &mut path_buf, "", f32::INFINITY, false, palette);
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
            let ws_resp = modern_text_edit(ui, &mut ws_buf, "", 240.0, false, palette);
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
        if toggle_switch(ui, &mut restore_tabs, tr(lang, "settings.restore_tabs"), palette)
            .clicked()
        {
            actions.push(UiAction::SetRestoreTabsOnStartup(restore_tabs));
        }
        let mut remember_size = config.remember_window_size;
        if toggle_switch(
            ui,
            &mut remember_size,
            tr(lang, "settings.remember_window_size"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetRememberWindowSize(remember_size));
        }
        let mut single_instance = config.single_instance;
        if toggle_switch(
            ui,
            &mut single_instance,
            tr(lang, "settings.single_instance"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetSingleInstance(single_instance));
        }
    });
}

fn parse_hex_rgb(raw: &str) -> Option<[u8; 3]> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

fn render_theme_mini_card(
    ui: &mut Ui,
    theme: ThemeKind,
    selected: bool,
    lang: Language,
    actions: &mut Vec<UiAction>,
) {
    let p = ThemePalette::from_theme(theme);
    let desired = Vec2::new(148.0, 66.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(7), p.bg_primary);
    // Miniature titlebar
    let top_rect = egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.min.y + 12.0));
    painter.rect_filled(
        top_rect,
        CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        },
        p.bg_secondary,
    );
    painter.circle_filled(egui::pos2(rect.min.x + 8.0, rect.min.y + 6.0), 2.2, p.error);
    painter.circle_filled(egui::pos2(rect.min.x + 15.0, rect.min.y + 6.0), 2.2, p.warning);
    painter.circle_filled(egui::pos2(rect.min.x + 22.0, rect.min.y + 6.0), 2.2, p.success);

    // Miniature sidebar
    let side_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 1.0, rect.min.y + 13.0),
        egui::pos2(rect.min.x + 34.0, rect.max.y - 20.0),
    );
    painter.rect_filled(side_rect, 0.0, p.bg_secondary);

    // Selected accent bar & row inside miniature list
    let row_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 38.0, rect.min.y + 16.0),
        egui::pos2(rect.max.x - 6.0, rect.min.y + 27.0),
    );
    painter.rect_filled(row_rect, CornerRadius::same(3), p.accent_subtle());
    painter.rect_filled(
        egui::Rect::from_min_size(row_rect.min, Vec2::new(3.0, row_rect.height())),
        CornerRadius::same(2),
        p.accent,
    );

    // Second inactive row
    let row2_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 38.0, rect.min.y + 30.0),
        egui::pos2(rect.max.x - 24.0, rect.min.y + 39.0),
    );
    painter.rect_filled(row2_rect, CornerRadius::same(2), p.bg_elevated);

    // Theme label footer
    let label_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 7.0, rect.max.y - 19.0),
        egui::pos2(rect.max.x - 7.0, rect.max.y - 3.0),
    );
    painter.text(
        label_rect.left_center(),
        egui::Align2::LEFT_CENTER,
        tr(lang, theme.i18n_key()),
        egui::FontId::proportional(11.5),
        p.text_primary,
    );

    let border_col = if selected {
        p.accent
    } else if resp.hovered() {
        p.text_secondary
    } else {
        p.border
    };
    painter.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, border_col),
        egui::StrokeKind::Inside,
    );

    if resp.clicked() {
        actions.push(UiAction::SetTheme(theme));
    }
}

fn render_style_architecture_card(
    ui: &mut Ui,
    style: UiStyle,
    selected: bool,
    palette: &ThemePalette,
    lang: Language,
    actions: &mut Vec<UiAction>,
) {
    let w = ui.available_width().max(200.0);
    let card_r = CornerRadius::same(style_card_r(style));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 86.0), egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let bg = if selected {
        with_alpha(palette.accent, 28)
    } else if resp.hovered() {
        palette.bg_hover
    } else {
        palette.bg_elevated
    };
    let brd = if selected {
        Stroke::new(1.8_f32, palette.accent)
    } else if resp.hovered() {
        Stroke::new(1.0_f32, with_alpha(palette.accent, 140))
    } else {
        palette.control_stroke()
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, card_r, bg);
    painter.rect_stroke(rect, card_r, brd, egui::StrokeKind::Inside);

    // Left wireframe preview (`88 x 62`) illustrating surface architecture visually
    let wf = egui::Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.top() + 12.0), Vec2::new(88.0, 62.0));
    let wf_bg = if matches!(style, UiStyle::ArcSpatial | UiStyle::BentoCards) {
        palette.bg_recessed
    } else {
        palette.bg_primary
    };
    painter.rect_filled(wf, CornerRadius::same(style_card_r(style).min(8)), wf_bg);
    painter.rect_stroke(
        wf,
        CornerRadius::same(style_card_r(style).min(8)),
        Stroke::new(1.0_f32, with_alpha(palette.border, 140)),
        egui::StrokeKind::Inside,
    );

    let gutter = if matches!(style, UiStyle::ArcSpatial | UiStyle::BentoCards) {
        4.0_f32
    } else {
        1.0_f32
    };
    let side_r = egui::Rect::from_min_max(
        Pos2::new(wf.left() + gutter, wf.top() + gutter),
        Pos2::new(wf.left() + 26.0, wf.bottom() - gutter),
    );
    painter.rect_filled(
        side_r,
        CornerRadius::same(if matches!(style, UiStyle::ArcSpatial | UiStyle::BentoCards) { 4 } else { 0 }),
        palette.bg_secondary,
    );

    // Top tab pill inside wireframe canvas
    let tab_x = side_r.right() + gutter + 2.0;
    let tab_r = egui::Rect::from_min_size(Pos2::new(tab_x, wf.top() + gutter + 2.0), Vec2::new(26.0, 9.0));
    painter.rect_filled(
        tab_r,
        CornerRadius::same(if matches!(style, UiStyle::ArcSpatial) { 4 } else { 2 }),
        with_alpha(palette.accent, 190),
    );
    // Selected file row inside wireframe
    let row_r = egui::Rect::from_min_max(
        Pos2::new(tab_x, tab_r.bottom() + 5.0),
        Pos2::new(wf.right() - gutter - 3.0, tab_r.bottom() + 16.0),
    );
    painter.rect_filled(
        row_r,
        CornerRadius::same(if matches!(style, UiStyle::LinearMinimal) { 2 } else { 4 }),
        with_alpha(palette.accent, 65),
    );
    let row2_r = egui::Rect::from_min_max(
        Pos2::new(tab_x, row_r.bottom() + 4.0),
        Pos2::new(wf.right() - gutter - 12.0, row_r.bottom() + 13.0),
    );
    painter.rect_filled(row2_r, CornerRadius::same(2), palette.bg_secondary);

    // Text title & description on right
    let text_left = wf.right() + 12.0;
    let title_col = if selected { palette.accent } else { palette.text_primary };
    let tg = painter.layout_no_wrap(
        tr(lang, style.i18n_key()).to_string(),
        egui::FontId::proportional(13.5),
        title_col,
    );
    painter.galley(Pos2::new(text_left, rect.top() + 14.0), tg, title_col);

    let desc_galley = painter.layout(
        tr(lang, style.desc_key()).to_string(),
        egui::FontId::proportional(11.5),
        palette.text_secondary,
        (rect.right() - text_left - 12.0).max(80.0),
    );
    painter.galley(Pos2::new(text_left, rect.top() + 34.0), desc_galley, palette.text_secondary);

    if resp.clicked() {
        actions.push(UiAction::SetUiStyle(style));
    }
}

fn style_card_r(style: UiStyle) -> u8 {
    match style {
        UiStyle::ModernFluent => 10,
        UiStyle::ArcSpatial => 13,
        UiStyle::LinearMinimal => 6,
        UiStyle::BentoCards => 13,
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

    // 1. Architectural Design Style (Geometry, Tabs & Floating Islands)
    full_width_card(ui, Some(tr(lang, "style.label")), palette, |ui| {
        ui.columns(2, |cols| {
            render_style_architecture_card(
                &mut cols[0],
                UiStyle::ModernFluent,
                config.ui_style == UiStyle::ModernFluent,
                palette,
                lang,
                actions,
            );
            render_style_architecture_card(
                &mut cols[1],
                UiStyle::ArcSpatial,
                config.ui_style == UiStyle::ArcSpatial,
                palette,
                lang,
                actions,
            );
        });
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            render_style_architecture_card(
                &mut cols[0],
                UiStyle::LinearMinimal,
                config.ui_style == UiStyle::LinearMinimal,
                palette,
                lang,
                actions,
            );
            render_style_architecture_card(
                &mut cols[1],
                UiStyle::BentoCards,
                config.ui_style == UiStyle::BentoCards,
                palette,
                lang,
                actions,
            );
        });
    });

    ui.add_space(10.0);

    // 2. Live Theme + Style Preview Strip
    full_width_card(ui, Some(tr(lang, "settings.live_preview")), palette, |ui| {
        let preview_bg = if palette.floating_islands() {
            palette.bg_recessed
        } else {
            palette.bg_primary
        };
        let island_r = CornerRadius::same(palette.card_radius().min(12));
        egui::Frame::new()
            .fill(preview_bg)
            .stroke(palette.card_stroke())
            .corner_radius(island_r)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(palette.bg_secondary)
                        .stroke(if palette.floating_islands() {
                            palette.card_stroke()
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(palette.btn_radius()))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(tr(lang, "nav.this_pc"))
                                    .small()
                                    .color(palette.text_secondary),
                            );
                            ui.label(
                                RichText::new(tr(lang, "folder.desktop"))
                                    .small()
                                    .strong()
                                    .color(palette.accent),
                            );
                        });
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        egui::Frame::new()
                            .fill(with_alpha(palette.accent, 34))
                            .stroke(Stroke::new(1.0_f32, with_alpha(palette.accent, 170)))
                            .corner_radius(CornerRadius::same(palette.btn_radius()))
                            .inner_margin(Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("src/main.rs")
                                            .small()
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                    ui.label(
                                        RichText::new("M")
                                            .small()
                                            .strong()
                                            .color(palette.warning),
                                    );
                                    ui.label(
                                        RichText::new("24.8 KB")
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                });
                            });
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("README.md")
                                    .small()
                                    .color(palette.text_secondary),
                            );
                            ui.label(
                                RichText::new(tr(lang, "settings.preview.synced"))
                                    .small()
                                    .color(palette.success),
                            );
                        });
                    });
                });
            });
    });

    ui.add_space(10.0);

    // 3. Grouped Theme Studio Cards + Accent Customizer
    full_width_card(ui, Some(tr(lang, "theme.label")), palette, |ui| {
        ui.label(
            RichText::new(tr(lang, "theme.group.dark"))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for theme in ThemeKind::DARK_THEMES {
                render_theme_mini_card(ui, theme, config.theme == theme, lang, actions);
            }
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new(tr(lang, "theme.group.light"))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for theme in ThemeKind::LIGHT_THEMES {
                render_theme_mini_card(ui, theme, config.theme == theme, lang, actions);
            }
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new(tr(lang, "theme.group.a11y"))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            render_theme_mini_card(
                ui,
                ThemeKind::HighContrast,
                config.theme == ThemeKind::HighContrast,
                lang,
                actions,
            );
        });

        ui.add_space(12.0);
        ui.label(
            RichText::new(tr(lang, "settings.custom_accent"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (rgb, hex) in ACCENT_PRESETS {
                let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let is_sel = config.custom_accent == Some(rgb);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(24.0, 24.0), egui::Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.painter().circle_filled(rect.center(), 10.0, col);
                if is_sel {
                    ui.painter().circle_stroke(
                        rect.center(),
                        12.5,
                        Stroke::new(2.0_f32, palette.text_primary),
                    );
                }
                if resp.on_hover_text(hex).clicked() {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(Id::new("velofm_settings_hex_accent_input"), hex.to_string());
                    });
                    actions.push(UiAction::SetCustomAccent(Some(rgb)));
                }
            }
            if modern_button_small(
                ui,
                tr(lang, "settings.reset_accent"),
                ButtonVariant::Ghost,
                config.custom_accent.is_some(),
                palette,
            )
            .clicked()
            {
                ui.ctx().data_mut(|d| {
                    d.remove_temp::<String>(Id::new("velofm_settings_hex_accent_input"));
                });
                actions.push(UiAction::SetCustomAccent(None));
            }
        });

        ui.add_space(8.0);
        let hex_id = Id::new("velofm_settings_hex_accent_input");
        let default_hex = config
            .custom_accent
            .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
            .unwrap_or_else(|| {
                format!(
                    "#{:02X}{:02X}{:02X}",
                    palette.accent.r(),
                    palette.accent.g(),
                    palette.accent.b()
                )
            });
        let mut hex_str = ui
            .ctx()
            .data(|d| d.get_temp::<String>(hex_id))
            .unwrap_or(default_hex);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.hex_accent"));
            let resp = modern_text_edit(ui, &mut hex_str, "#4C8DFF", 108.0, false, palette);
            let parsed = parse_hex_rgb(&hex_str);
            if let Some(rgb) = parsed {
                let (sw, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(sw.center(), 9.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let clicked = modern_button_small(
                ui,
                tr(lang, "modal.confirm"),
                ButtonVariant::SubtleAccent,
                parsed.is_some(),
                palette,
            )
            .clicked();
            if (enter || clicked) && parsed.is_some() {
                if let Some(rgb) = parsed {
                    actions.push(UiAction::SetCustomAccent(Some(rgb)));
                }
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(hex_id, hex_str));
    });

    ui.add_space(10.0);

    // 4. Density & Typography
    full_width_card(ui, Some(tr(lang, "density.label")), palette, |ui| {
        let mut active_density = config.density;
        let d_items = [
            (UiDensity::Compact, tr(lang, UiDensity::Compact.i18n_key())),
            (UiDensity::Default, tr(lang, UiDensity::Default.i18n_key())),
            (
                UiDensity::Comfortable,
                tr(lang, UiDensity::Comfortable.i18n_key()),
            ),
        ];
        if segmented_control(ui, &d_items, &mut active_density, true, palette) {
            actions.push(UiAction::SetDensity(active_density));
        }

        ui.add_space(10.0);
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

    ui.add_space(10.0);

    // 5. Visual chrome toggles (modern pill switches)
    full_width_card(ui, None, palette, |ui| {
        let mut folder_col = config.show_folder_icons_color;
        if toggle_switch(
            ui,
            &mut folder_col,
            tr(lang, "settings.folder_icons_color"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetShowFolderIconsColor(folder_col));
        }
        let mut size_bars = config.show_inline_size_bars;
        if toggle_switch(
            ui,
            &mut size_bars,
            tr(lang, "settings.inline_size_bars"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetShowInlineSizeBars(size_bars));
        }
        let mut status_lat = config.show_status_latency;
        if toggle_switch(
            ui,
            &mut status_lat,
            tr(lang, "settings.status_latency"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetShowStatusLatency(status_lat));
        }
        let mut compact_tabs = config.compact_tab_titles;
        if toggle_switch(
            ui,
            &mut compact_tabs,
            tr(lang, "settings.compact_tab_titles"),
            palette,
        )
        .clicked()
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

    full_width_card(ui, None, palette, |ui| {
        let mut active_vm = config.default_view_mode;
        let vm_opts = [
            (ViewMode::Details, tr(lang, "view.details")),
            (ViewMode::Grid, tr(lang, "view.grid")),
            (ViewMode::CompactList, tr(lang, "view.compact")),
        ];
        ui.label(
            RichText::new(tr(lang, "settings.default_view"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        if segmented_control(ui, &vm_opts, &mut active_vm, true, palette) {
            actions.push(UiAction::SetDefaultViewMode(active_vm));
        }

        ui.add_space(10.0);
        let mut active_cm = config.click_mode;
        let cm_opts = [
            (ClickMode::DoubleClick, tr(lang, ClickMode::DoubleClick.i18n_key())),
            (ClickMode::SingleClick, tr(lang, ClickMode::SingleClick.i18n_key())),
        ];
        ui.label(
            RichText::new(tr(lang, "settings.click_mode"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        if segmented_control(ui, &cm_opts, &mut active_cm, true, palette) {
            actions.push(UiAction::SetClickMode(active_cm));
        }

        ui.add_space(10.0);
        let mut active_bs = config.backspace_action;
        let bs_opts: Vec<(BackspaceAction, &str)> = BackspaceAction::ALL
            .iter()
            .map(|&act| (act, tr(lang, act.i18n_key())))
            .collect();
        ui.label(
            RichText::new(tr(lang, "settings.backspace_action"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        if segmented_control(ui, &bs_opts, &mut active_bs, true, palette) {
            actions.push(UiAction::SetBackspaceAction(active_bs));
        }

        ui.add_space(10.0);
        let mut active_sc = config.default_sort_col;
        let sc_opts = [
            (SortColumn::Name, tr(lang, "col.name")),
            (SortColumn::Size, tr(lang, "col.size")),
            (SortColumn::Modified, tr(lang, "col.modified")),
            (SortColumn::Type, tr(lang, "col.type")),
            (SortColumn::Extension, tr(lang, "col.ext")),
        ];
        ui.label(
            RichText::new(tr(lang, "settings.default_sort_col"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        if segmented_control(ui, &sc_opts, &mut active_sc, true, palette) {
            actions.push(UiAction::SetDefaultSort {
                col: active_sc,
                dir: config.default_sort_dir,
            });
        }

        ui.add_space(10.0);
        let mut active_dir = config.default_sort_dir;
        let dir_opts = [
            (SortDirection::Ascending, tr(lang, "settings.sort_asc")),
            (SortDirection::Descending, tr(lang, "settings.sort_desc")),
        ];
        ui.label(
            RichText::new(tr(lang, "settings.default_sort_dir"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        if segmented_control(ui, &dir_opts, &mut active_dir, true, palette) {
            actions.push(UiAction::SetDefaultSort {
                col: config.default_sort_col,
                dir: active_dir,
            });
        }

        ui.add_space(10.0);
        let mut active_df = config.date_format;
        let df_opts: Vec<(DateFormat, &str)> = DateFormat::ALL
            .iter()
            .map(|&fmt| (fmt, tr(lang, fmt.i18n_key())))
            .collect();
        ui.label(
            RichText::new(tr(lang, "settings.date_format"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        ui.add_space(4.0);
        if segmented_control(ui, &df_opts, &mut active_df, true, palette) {
            actions.push(UiAction::SetDateFormat(active_df));
        }
    });

    ui.add_space(8.0);

    full_width_card(ui, None, palette, |ui| {
        let mut folders_first = config.folders_first;
        if toggle_switch(
            ui,
            &mut folders_first,
            tr(lang, "settings.folders_first"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::ToggleFoldersFirst);
        }
        let mut natural_sort = config.natural_sort;
        if toggle_switch(
            ui,
            &mut natural_sort,
            tr(lang, "settings.natural_sort"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetNaturalSort(natural_sort));
        }
        let mut show_hidden = config.show_hidden;
        if toggle_switch(
            ui,
            &mut show_hidden,
            tr(lang, "settings.show_hidden"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::ToggleHidden);
        }
        let mut show_sys = config.show_system_files;
        if toggle_switch(
            ui,
            &mut show_sys,
            tr(lang, "settings.show_system_files"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetShowSystemFiles(show_sys));
        }
        let mut show_ext = config.show_extensions;
        if toggle_switch(
            ui,
            &mut show_ext,
            tr(lang, "settings.show_extensions"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::ToggleExtensions);
        }
        let mut open_archives = config.open_archives_internally;
        if toggle_switch(
            ui,
            &mut open_archives,
            tr(lang, "settings.open_archives_internally"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetOpenArchivesInternally(open_archives));
        }
    });

    ui.add_space(8.0);

    full_width_card(ui, Some(tr(lang, "settings.visible_columns")), palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for col in DetailsColumn::ALL {
                let mut vis = config.visible_columns.is_visible(col);
                if toggle_switch_only(ui, &mut vis, palette).clicked() {
                    actions.push(UiAction::ToggleColumn(col));
                }
                ui.label(RichText::new(tr(lang, col.i18n_key())).color(palette.text_primary));
                ui.add_space(8.0);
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

    full_width_card(ui, None, palette, |ui| {
        let mut confirm_del = config.confirm_delete;
        if toggle_switch(
            ui,
            &mut confirm_del,
            tr(lang, "settings.confirm_delete"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetConfirmDelete(confirm_del));
        }
        let mut confirm_perm = config.confirm_permanent_delete;
        if toggle_switch(
            ui,
            &mut confirm_perm,
            tr(lang, "settings.confirm_permanent_delete"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetConfirmPermanentDelete(confirm_perm));
        }
        let mut default_perm = config.default_delete_permanent;
        if toggle_switch(
            ui,
            &mut default_perm,
            tr(lang, "settings.default_delete_permanent"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetDefaultDeletePermanent(default_perm));
        }
        let mut calc_props = config.calculate_dir_size_on_properties;
        if toggle_switch(
            ui,
            &mut calc_props,
            tr(lang, "settings.calc_dir_size_props"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetCalcDirSizeOnProperties(calc_props));
        }
    });

    ui.add_space(8.0);

    full_width_card(ui, None, palette, |ui| {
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

    full_width_card(ui, None, palette, |ui| {
        let mut enable_thumbs = config.enable_thumbnails;
        if toggle_switch(
            ui,
            &mut enable_thumbs,
            tr(lang, "settings.enable_thumbnails"),
            palette,
        )
        .clicked()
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

        ui.add_space(6.0);
        if modern_button_small(
            ui,
            tr(lang, "settings.clear_thumb_cache"),
            ButtonVariant::Secondary,
            true,
            palette,
        )
        .clicked()
        {
            if let Ok(mut s) = shared_state(ui.ctx()).lock() {
                s.clear_thumbnail_cache_requested = true;
            }
            actions.push(UiAction::ClearThumbnailCache);
        }
    });

    ui.add_space(10.0);

    full_width_card(ui, None, palette, |ui| {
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
        if toggle_switch(
            ui,
            &mut watcher,
            tr(lang, "settings.enable_dir_watcher"),
            palette,
        )
        .clicked()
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
        if toggle_switch(
            ui,
            &mut git_status,
            tr(lang, "settings.enable_git_status"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetEnableGitStatus(git_status));
        }

        let mut skip_git_network = config.skip_git_on_network;
        if toggle_switch(
            ui,
            &mut skip_git_network,
            tr(lang, "settings.skip_git_network"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetSkipGitOnNetwork(skip_git_network));
        }

        let mut skip_cloud = config.skip_cloud_placeholders;
        if toggle_switch(
            ui,
            &mut skip_cloud,
            tr(lang, "settings.skip_cloud_placeholders"),
            palette,
        )
        .clicked()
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

    full_width_card(ui, None, palette, |ui| {
        let mut max_kb = config.preview_max_kb.clamp(64, 4096);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "settings.preview_max_kb"));
            if ui.add(egui::Slider::new(&mut max_kb, 64..=4096)).changed() {
                actions.push(UiAction::SetPreviewMaxKb(max_kb));
            }
        });

        let mut md_rendered = config.preview_markdown_rendered;
        if toggle_switch(
            ui,
            &mut md_rendered,
            tr(lang, "settings.preview_markdown_rendered"),
            palette,
        )
        .clicked()
        {
            actions.push(UiAction::SetPreviewMarkdownRendered(md_rendered));
        }

        let mut hex_fallback = config.preview_hex_fallback;
        if toggle_switch(
            ui,
            &mut hex_fallback,
            tr(lang, "settings.preview_hex_fallback"),
            palette,
        )
        .clicked()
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

    full_width_card(ui, None, palette, |ui| {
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
            if modern_text_edit(
                ui,
                &mut cmd_buf,
                "wt.exe -d {dir}",
                ui.available_width().max(180.0),
                false,
                palette,
            )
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
        if modern_text_edit(
            ui,
            &mut editor_buf,
            "code.exe {path}",
            ui.available_width().max(180.0),
            false,
            palette,
        )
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
    let screen = ctx.screen_rect();
    let modal_w = 680.0_f32.min((screen.width() - 32.0).max(400.0));
    let modal_h = 540.0_f32.min((screen.height() - 40.0).max(340.0));
    let scroll_h = (modal_h - 150.0).max(180.0);

    egui::Window::new(tr(lang, "action.shortcuts"))
        .id(Id::new("velofm_modal_shortcuts"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                tr(lang, "action.shortcuts"),
                None,
                |painter, r, col| {
                    paint_search_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );
            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ScrollArea::vertical()
                        .max_height(scroll_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            render_shortcuts_content(ui, snap);
                        });
                });
            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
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
        modern_text_edit(
            ui,
            &mut query,
            tr(lang, "shortcut.search_placeholder"),
            240.0,
            false,
            palette,
        );
        if !query.is_empty()
            && modern_button_small(ui, "×", ButtonVariant::Ghost, true, palette).clicked()
        {
            query.clear();
        }
    });
    ui.add_space(6.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(5.0);
        if modern_button_small(
            ui,
            tr(lang, "shortcut.all_categories"),
            if active_cat.is_none() {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            true,
            palette,
        )
        .clicked()
        {
            active_cat = None;
        }
        for cat in ShortcutCategory::ALL {
            if modern_button_small(
                ui,
                tr(lang, cat.i18n_key()),
                if active_cat == Some(cat) {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                true,
                palette,
            )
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

        full_width_card(ui, Some(tr(lang, cat.i18n_key())), palette, |ui| {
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
    full_width_card(ui, Some(tr(lang, "settings.default_explorer")), palette, |ui| {
        ui.horizontal(|ui| {
            let (badge, col) = if status.is_default_explorer {
                (tr(lang, "settings.status_active"), palette.success)
            } else {
                (tr(lang, "settings.status_inactive"), palette.text_secondary)
            };
            ui.label(RichText::new(badge).strong().color(col));

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if *sys_loading {
                    ui.spinner();
                } else if modern_button_small(
                    ui,
                    tr(lang, "nav.refresh"),
                    ButtonVariant::Ghost,
                    true,
                    palette,
                )
                .clicked()
                {
                    *sys_loading = true;
                    actions.push(UiAction::QuerySystemIntegrationStatus);
                }
                if !status.is_default_explorer {
                    if modern_button_small(
                        ui,
                        tr(lang, "settings.set_default_explorer"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *sys_loading = true;
                        actions.push(UiAction::InstallDefaultFileManager);
                    }
                } else if modern_button_small(
                    ui,
                    tr(lang, "settings.restore_explorer"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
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
                if modern_button_small(
                    ui,
                    tr(lang, "context.open_with_velofm"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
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
                if modern_button_small(
                    ui,
                    tr(lang, "settings.start_menu_shortcut"),
                    ButtonVariant::Secondary,
                    true,
                    palette,
                )
                .clicked()
                {
                    *sys_loading = true;
                    actions.push(UiAction::CreateStartMenuShortcut);
                }
            });
        });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(lang, "setup.title"))
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if modern_button(
                    ui,
                    tr(lang, "setup.launch_wizard"),
                    ButtonVariant::SubtleAccent,
                    true,
                    palette,
                )
                .clicked()
                {
                    actions.push(UiAction::LaunchSetupWizard);
                }
            });
        });
    });

    ui.add_space(8.0);

    // Auto-Updater Card
    render_updates_card(ui, snap.config, snap, actions);

    ui.add_space(8.0);

    // Configuration File & Maintenance
    full_width_card(ui, Some(tr(lang, "settings.config_path")), palette, |ui| {
        let cfg_p = config_path().display().to_string();
        ui.horizontal(|ui| {
            ui.allocate_ui(
                Vec2::new((ui.available_width() - 80.0).max(120.0), 18.0),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&cfg_p)
                                .small()
                                .monospace()
                                .color(palette.text_secondary),
                        )
                        .truncate(),
                    );
                },
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if modern_button_small(
                    ui,
                    tr(lang, "action.copy"),
                    ButtonVariant::Ghost,
                    true,
                    palette,
                )
                .clicked()
                {
                    ui.ctx().copy_text(cfg_p);
                }
            });
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            if modern_button_small(
                ui,
                tr(lang, "settings.open_config_folder"),
                ButtonVariant::Secondary,
                true,
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::OpenConfigFolder);
            }
            if modern_button_small(
                ui,
                tr(lang, "settings.export"),
                ButtonVariant::Secondary,
                true,
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::ExportConfig(None));
            }
            if modern_button_small(
                ui,
                tr(lang, "settings.import"),
                ButtonVariant::Secondary,
                true,
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::ImportConfig(None));
            }
            if modern_button_small(
                ui,
                tr(lang, "settings.clear_recent_paths"),
                ButtonVariant::Secondary,
                true,
                palette,
            )
            .clicked()
            {
                actions.push(UiAction::ClearRecentPaths);
            }
            if modern_button_small(
                ui,
                tr(lang, "settings.reset_all"),
                ButtonVariant::Danger,
                true,
                palette,
            )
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

    full_width_card(ui, None, palette, |ui| {
        ui.horizontal(|ui| {
            if let Some(tex) = crate::ui::widgets::brand_icon_texture(ui.ctx()) {
                let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::hover());
                ui.painter().image(
                    tex.id(),
                    icon_r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.add_space(6.0);
            }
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
                        if modern_button_small(
                            ui,
                            tr(lang, "update.restart_apply"),
                            ButtonVariant::Primary,
                            true,
                            palette,
                        )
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
                        if modern_button_small(
                            ui,
                            tr(lang, "update.view_details"),
                            ButtonVariant::Primary,
                            true,
                            palette,
                        )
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
                        if modern_button_small(
                            ui,
                            tr(lang, "update.view_details"),
                            ButtonVariant::Secondary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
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
                        if modern_button_small(
                            ui,
                            tr(lang, "update.check_now"),
                            ButtonVariant::Secondary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::CheckForUpdates { manual: true });
                        }
                        ui.label(RichText::new(tr(lang, "update.up_to_date")).small().color(palette.success));
                    }
                    UpdateState::Error(_) => {
                        if modern_button_small(
                            ui,
                            tr(lang, "update.check_now"),
                            ButtonVariant::Secondary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::CheckForUpdates { manual: true });
                        }
                        ui.label(RichText::new(tr(lang, "update.status_error")).small().color(palette.error));
                    }
                    UpdateState::Idle => {
                        if modern_button_small(
                            ui,
                            tr(lang, "update.check_now"),
                            ButtonVariant::Secondary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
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

    let screen = ctx.screen_rect();
    let modal_w = 680.0_f32.min((screen.width() - 32.0).max(400.0));
    let modal_h = 520.0_f32.min((screen.height() - 40.0).max(340.0));
    let scroll_max_h = (modal_h - 210.0).max(160.0);
    let confirm_id = Id::new("velofm_recycle_confirm_empty");
    let mut confirming_empty = ctx.data(|d| d.get_temp::<bool>(confirm_id)).unwrap_or(false);

    egui::Window::new(tr(lang, "sidebar.recycle_bin"))
        .id(Id::new("velofm_modal_recycle_bin"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                tr(lang, "sidebar.recycle_bin"),
                Some(&format!("{} {}", items.len(), tr(lang, "status.items"))),
                |painter, r, col| {
                    paint_trash_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.horizontal(|ui| {
                        modern_text_edit(
                            ui,
                            filter,
                            tr(lang, "nav.filter_placeholder"),
                            230.0,
                            false,
                            palette,
                        );
                        if modern_button_small(
                            ui,
                            tr(lang, "nav.refresh"),
                            ButtonVariant::Secondary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::RefreshRecycleBin);
                        }
                        if loading {
                            ui.spinner();
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if confirming_empty {
                                if modern_button_small(
                                    ui,
                                    tr(lang, "modal.cancel"),
                                    ButtonVariant::Ghost,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    confirming_empty = false;
                                }
                                if modern_button_small(
                                    ui,
                                    tr(lang, "modal.confirm"),
                                    ButtonVariant::Danger,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::EmptyRecycleBin);
                                    confirming_empty = false;
                                }
                                ui.label(
                                    RichText::new(tr(lang, "recycle.confirm_empty"))
                                        .small()
                                        .strong()
                                        .color(palette.warning),
                                );
                            } else {
                                if modern_button_small(
                                    ui,
                                    tr(lang, "sidebar.empty_recycle_bin"),
                                    ButtonVariant::Danger,
                                    !items.is_empty(),
                                    palette,
                                )
                                .clicked()
                                {
                                    confirming_empty = true;
                                }
                                if modern_button_small(
                                    ui,
                                    tr(lang, "sidebar.restore_recycle"),
                                    ButtonVariant::Primary,
                                    !selected.is_empty(),
                                    palette,
                                )
                                .clicked()
                                {
                                    let paths: Vec<PathBuf> = selected.drain().collect();
                                    actions.push(UiAction::RestoreRecycleItems(paths));
                                }
                            }
                        });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if modern_button_small(
                            ui,
                            tr(lang, "action.select_all"),
                            ButtonVariant::Ghost,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            for it in items {
                                selected.insert(it.original_path.clone());
                            }
                        }
                        if modern_button_small(
                            ui,
                            tr(lang, "action.clear_selection"),
                            ButtonVariant::Ghost,
                            true,
                            palette,
                        )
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

                    ui.add_space(6.0);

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

                    full_width_card(ui, None, palette, |ui| {
                        if filtered.is_empty() && !loading {
                            ui.set_min_height(scroll_max_h);
                            ui.centered_and_justified(|ui| {
                                ui.label(
                                    RichText::new(tr(lang, "status.empty_dir")).color(palette.text_muted),
                                );
                            });
                        } else {
                            ScrollArea::vertical()
                                .max_height(scroll_max_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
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
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(parent)
                                                        .small()
                                                        .monospace()
                                                        .color(palette.text_muted),
                                                )
                                                .truncate(),
                                            );
                                        });
                                    }
                                });
                        }
                    });
                });

            modal_footer_bar(
                ui,
                palette,
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "action.reveal_explorer"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        let _ = crate::platform::windows_api::shell_open(std::path::Path::new(
                            "shell:RecycleBinFolder",
                        ));
                    }
                },
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
        });
    ctx.data_mut(|d| d.insert_temp(confirm_id, confirming_empty));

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

    let screen = ctx.screen_rect();
    let modal_w = 580.0_f32.min((screen.width() - 32.0).max(420.0));
    let modal_h = 480.0_f32.min((screen.height() - 48.0).max(340.0));
    let mut open = true;

    egui::Window::new(tr(lang, "update.modal_title"))
        .id(Id::new("velofm_modal_updater"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            let cur_ver = env!("CARGO_PKG_VERSION");
            let sub_hdr = format!("{}: v{cur_ver}", tr(lang, "update.current_version"));
            modal_hero_header(
                ui,
                tr(lang, "update.modal_title"),
                Some(&sub_hdr),
                |painter, r, col| {
                    paint_update_icon(painter, r, col);
                },
                |_| {},
                palette,
                close_now,
            );

            let body_h = (modal_h - 146.0).max(200.0);
            let release_opt = match &state {
                UpdateState::Available(r)
                | UpdateState::Downloading { release: r, .. }
                | UpdateState::Verifying { release: r }
                | UpdateState::ReadyToInstall { release: r, .. } => Some(r),
                _ => None,
            };

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(200.0));
                    ui.set_min_height(body_h);

                    if let Some(release) = release_opt {
                        full_width_card(ui, None, palette, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(tr_fmt(
                                        lang,
                                        "update.version_arrow",
                                        &[("current", cur_ver), ("next", &release.version)],
                                    ))
                                    .size(18.0)
                                    .strong()
                                    .color(palette.accent),
                                );
                                if release.prerelease {
                                    egui::Frame::new()
                                        .fill(palette.bg_elevated)
                                        .stroke(Stroke::new(1.0_f32, palette.warning))
                                        .corner_radius(CornerRadius::same(palette.pill_radius()))
                                        .inner_margin(Margin::symmetric(8, 2))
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
                        });

                        ui.add_space(10.0);
                        let notes = if release.body.trim().is_empty() {
                            tr(lang, "update.no_notes")
                        } else {
                            release.body.trim()
                        };
                        let notes_h = (body_h - 150.0).clamp(110.0, 210.0);
                        full_width_card(ui, Some(tr(lang, "update.release_notes")), palette, |ui| {
                            ScrollArea::vertical()
                                .id_salt("velofm_updater_notes_scroll")
                                .max_height(notes_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(notes).color(palette.text_secondary));
                                });
                        });

                        match &state {
                            UpdateState::Downloading {
                                downloaded_bytes,
                                total_bytes,
                                ..
                            } => {
                                ui.add_space(8.0);
                                let frac = total_bytes
                                    .filter(|&t| t > 0)
                                    .map(|t| {
                                        (*downloaded_bytes as f32 / t as f32).clamp(0.0, 1.0)
                                    })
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
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new(tr(lang, "update.verifying"))
                                            .color(palette.warning),
                                    );
                                });
                            }
                            _ => {}
                        }
                    } else {
                        full_width_card(
                            ui,
                            Some(tr(lang, "update.current_version")),
                            palette,
                            |ui| {
                                ui.label(
                                    RichText::new(format!("VeloFM v{cur_ver}"))
                                        .size(20.0)
                                        .strong()
                                        .color(palette.accent),
                                );
                                ui.add_space(8.0);
                                match &state {
                                    UpdateState::Checking => {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label(
                                                RichText::new(tr(lang, "update.checking"))
                                                    .color(palette.accent),
                                            );
                                        });
                                    }
                                    UpdateState::UpToDate { .. } | UpdateState::Idle => {
                                        ui.label(
                                            RichText::new(tr_fmt(
                                                lang,
                                                "update.up_to_date_ver",
                                                &[("version", cur_ver)],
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
                            },
                        );
                    }
                });

            let rel_url = release_opt.map(|r| r.html_url.clone()).unwrap_or_else(|| {
                "https://github.com/MuharremDidici/VeloFM/releases".to_string()
            });
            let skip_ver = match &state {
                UpdateState::Available(r) => Some(r.version.clone()),
                _ => None,
            };
            let is_avail = matches!(state, UpdateState::Available(_));
            let is_dl = matches!(state, UpdateState::Downloading { .. });
            let is_ready = matches!(state, UpdateState::ReadyToInstall { .. });
            let is_checking = matches!(state, UpdateState::Checking);

            let mut act_open_gh = false;
            let mut act_skip = false;
            let mut act_dl = false;
            let mut act_cancel_dl = false;
            let mut act_restart = false;
            let mut act_check = false;

            modal_footer_bar(
                ui,
                palette,
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "update.open_github"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        act_open_gh = true;
                    }
                    if skip_ver.is_some()
                        && modern_button(
                            ui,
                            tr(lang, "update.skip_version"),
                            ButtonVariant::Ghost,
                            true,
                            palette,
                        )
                        .clicked()
                    {
                        act_skip = true;
                    }
                },
                |ui| {
                    if is_avail {
                        if modern_button(
                            ui,
                            tr(lang, "update.download_install"),
                            ButtonVariant::Primary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            act_dl = true;
                        }
                    } else if is_dl {
                        if modern_button(
                            ui,
                            tr(lang, "modal.cancel"),
                            ButtonVariant::Danger,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            act_cancel_dl = true;
                        }
                    } else if is_ready {
                        if modern_button(
                            ui,
                            tr(lang, "update.restart_apply"),
                            ButtonVariant::Primary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            act_restart = true;
                        }
                    } else if modern_button(
                        ui,
                        tr(lang, "update.check_now"),
                        ButtonVariant::Primary,
                        !is_checking,
                        palette,
                    )
                    .clicked()
                    {
                        act_check = true;
                    }

                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Secondary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );

            if act_open_gh {
                ctx.open_url(egui::OpenUrl::new_tab(&rel_url));
            }
            if act_skip {
                if let Some(v) = skip_ver {
                    actions.push(UiAction::SkipUpdateVersion(v));
                }
            }
            if act_dl {
                actions.push(UiAction::DownloadUpdate);
            }
            if act_cancel_dl {
                actions.push(UiAction::CancelUpdateDownload);
            }
            if act_restart {
                actions.push(UiAction::InstallAndRestartUpdate);
            }
            if act_check {
                actions.push(UiAction::CheckForUpdates { manual: true });
            }
        });

    if !open {
        *close_now = true;
    }
}

// ============================================================================
// Network Hub & Remote File Browser Modals
// ============================================================================

fn proto_short_key(proto: RemoteProtocol) -> &'static str {
    match proto {
        RemoteProtocol::Smb => "net.proto.smb.short",
        RemoteProtocol::WebDav => "net.proto.webdav.short",
        RemoteProtocol::Ftp => "net.proto.ftp.short",
        RemoteProtocol::Sftp => "net.proto.sftp.short",
    }
}

fn dispatch_network_connect(
    ctx: &egui::Context,
    state: &mut NetworkHubState,
    actions: &mut Vec<UiAction>,
) {
    let host_trimmed = state.host.trim().to_string();
    if host_trimmed.is_empty() {
        return;
    }
    let port = state
        .port_text
        .trim()
        .parse::<u16>()
        .unwrap_or_else(|_| state.protocol.default_port());
    let is_drive_proto = matches!(state.protocol, RemoteProtocol::Smb | RemoteProtocol::WebDav);

    state.status_error = None;
    let bm_name = if state.bookmark_name.trim().is_empty() {
        host_trimmed.clone()
    } else {
        state.bookmark_name.trim().to_string()
    };
    let normalized = if is_drive_proto {
        crate::platform::network::normalize_remote_target(
            state.protocol,
            &host_trimmed,
            port,
            &state.remote_path,
        )
    } else {
        host_trimmed.clone()
    };
    let bookmark = if state.save_bookmark {
        Some(SavedNetworkLocation {
            id: format!("net_{}", Utc::now().timestamp_millis()),
            name: bm_name,
            protocol: state.protocol,
            host: normalized.clone(),
            port,
            remote_path: if state.remote_path.trim().is_empty() {
                if is_drive_proto {
                    String::new()
                } else {
                    "/".to_string()
                }
            } else {
                state.remote_path.trim().to_string()
            },
            username: if state.use_credentials || !is_drive_proto {
                state.username.trim().to_string()
            } else {
                String::new()
            },
            drive_letter: if is_drive_proto {
                state.drive_letter.clone()
            } else {
                None
            },
            reconnect_on_startup: is_drive_proto && state.persistent,
        })
    } else {
        None
    };

    if is_drive_proto {
        state.connecting = true;
        actions.push(UiAction::MapNetworkDrive {
            drive_letter: state.drive_letter.clone(),
            remote_path: normalized,
            username: (state.use_credentials && !state.username.trim().is_empty())
                .then(|| state.username.trim().to_string()),
            password: (state.use_credentials && !state.password.is_empty())
                .then(|| state.password.clone()),
            persistent: state.persistent,
            open_after_connect: true,
            save_bookmark: bookmark,
        });
    } else {
        if let Some(bm) = &bookmark {
            actions.push(UiAction::SaveNetworkLocation(bm.clone()));
        }
        let loc = bookmark.unwrap_or_else(|| SavedNetworkLocation {
            id: "session_remote".to_string(),
            name: host_trimmed.clone(),
            protocol: state.protocol,
            host: host_trimmed,
            port,
            remote_path: if state.remote_path.trim().is_empty() {
                "/".to_string()
            } else {
                state.remote_path.trim().to_string()
            },
            username: state.username.trim().to_string(),
            drive_letter: None,
            reconnect_on_startup: false,
        });
        if let Ok(mut s) = shared_state(ctx).lock() {
            s.remote_browser.password = state.password.clone();
        }
        actions.push(UiAction::OpenRemoteBrowser(loc));
    }
}

fn render_network_hub_modal(
    ctx: &egui::Context,
    config: &AppConfig,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let screen = ctx.screen_rect();
    let modal_w = 720.0_f32.min((screen.width() - 32.0).max(480.0));
    let modal_h = 580.0_f32.min((screen.height() - 40.0).max(380.0));
    let scroll_max_h = (modal_h - 196.0).max(200.0);

    let (mut state, drives_snapshot, wsl_distros) = shared_state(ctx)
        .lock()
        .map(|mut s| {
            if s.network_hub.available_letters.is_empty() {
                s.network_hub.available_letters =
                    crate::platform::network::available_drive_letters();
            }
            (
                s.network_hub.clone(),
                s.drives_snapshot.clone(),
                s.wsl_distros.clone(),
            )
        })
        .unwrap_or_default();

    let mut open = true;
    egui::Window::new(tr(lang, "net.hub_title"))
        .id(Id::new("velofm_modal_network_hub"))
        .open(&mut open)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            modal_hero_header(
                ui,
                tr(lang, "net.hub_title"),
                Some(tr(lang, "net.hub_subtitle")),
                |painter, r, col| {
                    paint_network_icon(painter, r, col);
                },
                |ui| {
                    if modern_button_small(
                        ui,
                        tr(lang, "net.windows_wizard"),
                        ButtonVariant::Ghost,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        actions.push(UiAction::OpenWindowsMapDriveDialog);
                    }
                },
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(240.0));
                    let tabs = [
                        (NetworkHubTab::Connect, tr(lang, "net.tab.connect")),
                        (NetworkHubTab::Saved, tr(lang, "net.tab.saved")),
                        (NetworkHubTab::Discover, tr(lang, "net.tab.discover")),
                    ];
                    if segmented_control(ui, &tabs, &mut state.active_tab, true, palette)
                        && state.active_tab == NetworkHubTab::Discover
                        && state.lan_hosts.is_empty()
                        && !state.lan_scanning
                    {
                        state.lan_scanning = true;
                        actions.push(UiAction::DiscoverLanHosts);
                    }

                    ui.add_space(12.0);

                    ScrollArea::vertical()
                        .id_salt("velofm_net_hub_scroll")
                        .max_height(scroll_max_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            match state.active_tab {
                                NetworkHubTab::Connect => {
                                    render_network_tab_connect(ui, &mut state, snap);
                                }
                                NetworkHubTab::Saved => {
                                    render_network_tab_saved(
                                        ui,
                                        &mut state,
                                        config,
                                        &drives_snapshot,
                                        snap,
                                        actions,
                                        close_now,
                                    );
                                }
                                NetworkHubTab::Discover => {
                                    render_network_tab_discover(
                                        ui,
                                        &mut state,
                                        &wsl_distros,
                                        snap,
                                        actions,
                                        close_now,
                                    );
                                }
                            }
                        });
                });

            let host_trimmed = state.host.trim().to_string();
            let port = state
                .port_text
                .trim()
                .parse::<u16>()
                .unwrap_or_else(|_| state.protocol.default_port());

            let is_connect_tab = state.active_tab == NetworkHubTab::Connect;
            let can_action = !host_trimmed.is_empty();
            let is_testing = state.testing;
            let is_connecting = state.connecting;
            let proto_cur = state.protocol;
            let remote_path_cur = state.remote_path.clone();
            let mut do_test = false;
            let mut do_connect = false;

            modal_footer_bar(
                ui,
                palette,
                |ui| {
                    if is_connect_tab {
                        if modern_button(
                            ui,
                            tr(lang, "net.test_connection"),
                            ButtonVariant::Secondary,
                            can_action && !is_testing,
                            palette,
                        )
                        .clicked()
                        {
                            do_test = true;
                        }
                        if is_testing || is_connecting {
                            ui.add_space(6.0);
                            ui.spinner();
                        }
                    }
                },
                |ui| {
                    if is_connect_tab {
                        if modern_button(
                            ui,
                            tr(lang, "net.connect_open"),
                            ButtonVariant::Primary,
                            can_action && !is_connecting,
                            palette,
                        )
                        .clicked()
                        {
                            do_connect = true;
                        }
                        if modern_button(
                            ui,
                            tr(lang, "modal.close"),
                            ButtonVariant::Ghost,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            *close_now = true;
                        }
                    } else if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );

            if do_test {
                state.testing = true;
                state.test_result = None;
                state.status_error = None;
                actions.push(UiAction::TestNetworkConnection {
                    protocol: proto_cur,
                    host: host_trimmed.clone(),
                    port,
                    remote_path: remote_path_cur,
                });
            }
            if do_connect {
                dispatch_network_connect(ctx, &mut state, actions);
            }
        });

    if !open {
        *close_now = true;
    }

    if let Ok(mut s) = shared_state(ctx).lock() {
        s.network_hub = state;
    }
}

fn render_network_tab_connect(
    ui: &mut Ui,
    state: &mut NetworkHubState,
    snap: &UiContextSnapshot<'_>,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    // 4 Interactive Protocol Bento Cards
    ui.columns(4, |cols| {
        for (idx, proto) in RemoteProtocol::ALL.into_iter().enumerate() {
            let ui_col = &mut cols[idx];
            let selected = state.protocol == proto;
            let w = ui_col.available_width().max(110.0);
            let card_r = CornerRadius::same(palette.card_radius().min(12));
            let (rect, resp) = ui_col.allocate_exact_size(Vec2::new(w, 66.0), egui::Sense::click());
            if resp.hovered() {
                ui_col.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }

            let bg = if selected {
                with_alpha(palette.accent, 30)
            } else if resp.hovered() {
                palette.bg_hover
            } else {
                palette.bg_secondary
            };
            let brd = if selected {
                Stroke::new(1.6_f32, palette.accent)
            } else if resp.hovered() {
                Stroke::new(1.0_f32, with_alpha(palette.accent, 140))
            } else {
                palette.card_stroke()
            };
            let painter = ui_col.painter_at(rect);
            painter.rect_filled(rect, card_r, bg);
            painter.rect_stroke(rect, card_r, brd, egui::StrokeKind::Inside);

            let icon_r = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.top() + 11.0), Vec2::splat(16.0));
            let icon_col = if selected { palette.accent } else { palette.text_secondary };
            if matches!(proto, RemoteProtocol::Smb | RemoteProtocol::WebDav) {
                paint_network_icon(&painter, icon_r, icon_col);
            } else {
                paint_server_icon(&painter, icon_r, icon_col, palette);
            }

            let bg_fg = if selected { palette.accent } else { palette.text_primary };
            let title_g = painter.layout_no_wrap(
                proto.badge().to_string(),
                egui::FontId::proportional(13.0),
                bg_fg,
            );
            painter.galley(Pos2::new(icon_r.right() + 7.0, rect.top() + 11.0), title_g, bg_fg);

            let sub_g = painter.layout(
                tr(lang, proto_short_key(proto)).to_string(),
                egui::FontId::proportional(11.0),
                palette.text_muted,
                (rect.width() - 20.0).max(70.0),
            );
            painter.galley(Pos2::new(rect.left() + 10.0, rect.top() + 33.0), sub_g, palette.text_muted);

            if resp.clicked() {
                state.protocol = proto;
                state.port_text = proto.default_port().to_string();
                state.test_result = None;
                state.status_error = None;
            }
        }
    });

    ui.add_space(10.0);

    let is_drive_proto = matches!(state.protocol, RemoteProtocol::Smb | RemoteProtocol::WebDav);

    // Full-Width Stacked Modern Form Card (no Grid zebra striping)
    full_width_card(ui, None, palette, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        ui.label(
            RichText::new(tr(lang, "net.host_share"))
                .small()
                .strong()
                .color(palette.text_secondary),
        );
        modern_text_edit(
            ui,
            &mut state.host,
            tr(lang, "net.host_placeholder"),
            f32::INFINITY,
            false,
            palette,
        );

        if is_drive_proto {
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "net.drive_letter"))
                            .small()
                            .strong()
                            .color(palette.text_secondary),
                    );
                    let selected_letter = state
                        .drive_letter
                        .clone()
                        .unwrap_or_else(|| tr(lang, "net.letter_none").to_string());
                    egui::ComboBox::from_id_salt("velofm_net_drive_letter_cb")
                        .width(ui.available_width().max(150.0))
                        .selected_text(selected_letter)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    state.drive_letter.is_none(),
                                    tr(lang, "net.letter_none"),
                                )
                                .clicked()
                            {
                                state.drive_letter = None;
                            }
                            for letter in &state.available_letters {
                                let is_sel =
                                    state.drive_letter.as_deref() == Some(letter.as_str());
                                if ui.selectable_label(is_sel, letter).clicked() {
                                    state.drive_letter = Some(letter.clone());
                                }
                            }
                        });
                });

                cols[1].vertical(|ui| {
                    if state.save_bookmark {
                        ui.label(
                            RichText::new(tr(lang, "net.display_name"))
                                .small()
                                .strong()
                                .color(palette.text_secondary),
                        );
                        modern_text_edit(
                            ui,
                            &mut state.bookmark_name,
                            state.host.trim(),
                            f32::INFINITY,
                            false,
                            palette,
                        );
                    }
                });
            });
        } else {
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "net.remote_path"))
                            .small()
                            .strong()
                            .color(palette.text_secondary),
                    );
                    modern_text_edit(
                        ui,
                        &mut state.remote_path,
                        "/",
                        f32::INFINITY,
                        false,
                        palette,
                    );
                });
                cols[1].vertical(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "net.port"))
                            .small()
                            .strong()
                            .color(palette.text_secondary),
                    );
                    modern_text_edit(ui, &mut state.port_text, "22", f32::INFINITY, false, palette);
                });
            });
        }

        ui.add_space(2.0);
        if is_drive_proto {
            toggle_switch(
                ui,
                &mut state.persistent,
                tr(lang, "net.reconnect_signin"),
                palette,
            );
        }
        toggle_switch(
            ui,
            &mut state.use_credentials,
            tr(lang, "net.use_credentials"),
            palette,
        );

        if state.use_credentials || !is_drive_proto {
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "net.username"))
                            .small()
                            .strong()
                            .color(palette.text_secondary),
                    );
                    modern_text_edit(
                        ui,
                        &mut state.username,
                        tr(lang, "net.username"),
                        f32::INFINITY,
                        false,
                        palette,
                    );
                });
                cols[1].vertical(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "net.password"))
                            .small()
                            .strong()
                            .color(palette.text_secondary),
                    );
                    modern_text_edit(
                        ui,
                        &mut state.password,
                        "••••••••",
                        f32::INFINITY,
                        true,
                        palette,
                    );
                });
            });
        }

        toggle_switch(
            ui,
            &mut state.save_bookmark,
            tr(lang, "net.save_bookmark"),
            palette,
        );
        if state.save_bookmark && !is_drive_proto {
            ui.label(
                RichText::new(tr(lang, "net.display_name"))
                    .small()
                    .strong()
                    .color(palette.text_secondary),
            );
            modern_text_edit(
                ui,
                &mut state.bookmark_name,
                state.host.trim(),
                f32::INFINITY,
                false,
                palette,
            );
        }

        if let Some(res) = &state.test_result {
            let color = if res.reachable {
                palette.success
            } else {
                palette.error
            };
            let latency_suffix = res
                .latency_ms
                .map(|ms| format!(" ({ms} ms)"))
                .unwrap_or_default();
            egui::Frame::new()
                .fill(with_alpha(color, 24))
                .stroke(Stroke::new(1.0_f32, with_alpha(color, 130)))
                .corner_radius(CornerRadius::same(palette.btn_radius()))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{}{}", res.message, latency_suffix))
                            .small()
                            .strong()
                            .color(color),
                    );
                });
        }
        if let Some(err) = &state.status_error {
            egui::Frame::new()
                .fill(with_alpha(palette.error, 24))
                .stroke(Stroke::new(1.0_f32, with_alpha(palette.error, 130)))
                .corner_radius(CornerRadius::same(palette.btn_radius()))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.label(RichText::new(err).small().color(palette.error));
                });
        }
    });
}

fn render_network_tab_saved(
    ui: &mut Ui,
    state: &mut NetworkHubState,
    config: &AppConfig,
    drives: &[crate::model::DriveInfo],
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    full_width_card(ui, Some(tr(lang, "net.mapped_drives")), palette, |ui| {
        let mapped: Vec<_> = drives
            .iter()
            .filter(|d| d.kind == DriveKind::Network)
            .collect();
        if mapped.is_empty() {
            ui.label(RichText::new(tr(lang, "net.empty_mapped")).color(palette.text_muted));
        } else {
            for drive in mapped {
                egui::Frame::new()
                    .fill(palette.bg_elevated)
                    .stroke(palette.control_stroke())
                    .corner_radius(CornerRadius::same(palette.btn_radius()))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(Vec2::new(18.0, 18.0), egui::Sense::hover());
                            paint_network_icon(ui.painter(), icon_rect, palette.accent);
                            ui.vertical(|ui| {
                                let target_lbl = drive
                                    .remote_target
                                    .as_deref()
                                    .unwrap_or(drive.label.as_str());
                                ui.label(
                                    RichText::new(format!("{} — {}", drive.letter, target_lbl))
                                        .strong(),
                                );
                                if drive.total_bytes > 0 {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {} / {}",
                                            format_bytes(drive.free_bytes),
                                            tr(lang, "status.free"),
                                            format_bytes(drive.total_bytes)
                                        ))
                                        .small()
                                        .color(palette.text_muted),
                                    );
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if modern_button_small(
                                    ui,
                                    tr(lang, "net.disconnect"),
                                    ButtonVariant::Danger,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::DisconnectNetworkDrive {
                                        target: drive.letter.clone(),
                                        force: false,
                                    });
                                }
                                if let Some(remote) = &drive.remote_target {
                                    if modern_button_small(
                                        ui,
                                        tr(lang, "net.copy_unc"),
                                        ButtonVariant::Ghost,
                                        true,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::CopyPathText(vec![
                                            PathBuf::from(remote),
                                        ]));
                                    }
                                }
                                if modern_button_small(
                                    ui,
                                    tr(lang, "action.open"),
                                    ButtonVariant::Primary,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::Navigate {
                                        pane_id: snap.active_pane,
                                        path: drive.path.clone(),
                                    });
                                    *close_now = true;
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });

    ui.add_space(10.0);

    full_width_card(ui, Some(tr(lang, "net.saved_bookmarks")), palette, |ui| {
        if config.saved_network_locations.is_empty() {
            ui.label(RichText::new(tr(lang, "net.empty_saved")).color(palette.text_muted));
        } else {
            for loc in &config.saved_network_locations {
                egui::Frame::new()
                    .fill(palette.bg_elevated)
                    .stroke(palette.control_stroke())
                    .corner_radius(CornerRadius::same(palette.btn_radius()))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let badge_col = palette.accent;
                            egui::Frame::new()
                                .fill(with_alpha(badge_col, 28))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(7, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(loc.protocol.badge())
                                            .small()
                                            .strong()
                                            .color(badge_col),
                                    );
                                });
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&loc.name).strong());
                                let detail = if loc.remote_path.is_empty() {
                                    loc.host.clone()
                                } else {
                                    format!("{}:{} {}", loc.host, loc.port, loc.remote_path)
                                };
                                ui.label(RichText::new(detail).small().color(palette.text_muted));
                            });
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if modern_button_small(
                                    ui,
                                    tr(lang, "action.delete"),
                                    ButtonVariant::Danger,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    actions
                                        .push(UiAction::RemoveSavedNetworkLocation(loc.id.clone()));
                                }
                                if modern_button_small(
                                    ui,
                                    tr(lang, "action.open"),
                                    ButtonVariant::Primary,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    state.status_error = None;
                                    actions.push(UiAction::ConnectNetworkLocation(loc.clone()));
                                    if matches!(
                                        loc.protocol,
                                        RemoteProtocol::Smb | RemoteProtocol::WebDav
                                    ) {
                                        *close_now = true;
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });
}

fn render_network_tab_discover(
    ui: &mut Ui,
    state: &mut NetworkHubState,
    wsl_distros: &[crate::model::WslDistro],
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;

    full_width_card(ui, None, palette, |ui| {
        ui.horizontal(|ui| {
            if modern_button_small(
                ui,
                tr(lang, "net.scan_lan"),
                ButtonVariant::Primary,
                !state.lan_scanning,
                palette,
            )
            .clicked()
            {
                state.lan_scanning = true;
                state.status_error = None;
                actions.push(UiAction::DiscoverLanHosts);
            }
            if state.lan_scanning {
                ui.spinner();
                ui.label(
                    RichText::new(tr(lang, "net.scanning_lan")).color(palette.text_secondary),
                );
            }
        });

        ui.add_space(10.0);
        ui.columns(2, |cols| {
            cols[0].label(
                RichText::new(tr(lang, "net.lan_hosts"))
                    .small()
                    .strong()
                    .color(palette.text_secondary),
            );
            cols[0].add_space(4.0);
            for host in &state.lan_hosts {
                let selected = state.selected_host.as_deref() == Some(host.name.as_str());
                let resp = cols[0]
                    .horizontal(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(Vec2::new(16.0, 16.0), egui::Sense::hover());
                        paint_server_icon(ui.painter(), r, palette.accent, palette);
                        ui.selectable_label(selected, &host.name)
                    })
                    .inner;
                if resp.clicked() {
                    state.selected_host = Some(host.name.clone());
                    state.shares_loading = Some(host.name.clone());
                    actions.push(UiAction::EnumerateServerShares(host.name.clone()));
                }
            }

            let sel_label = state.selected_host.as_deref().unwrap_or("--").to_string();
            cols[1].label(
                RichText::new(format!("{} {}", tr(lang, "net.shares_on"), sel_label))
                    .small()
                    .strong()
                    .color(palette.text_secondary),
            );
            cols[1].add_space(4.0);
            if state.shares_loading.is_some() {
                cols[1].spinner();
            } else if let Some(host_name) = state.selected_host.clone() {
                if let Some(shares) = state.host_shares.get(&host_name) {
                    for share in shares {
                        cols[1].horizontal(|ui| {
                            let btn_reserve = 148.0;
                            let info_w = (ui.available_width() - btn_reserve).max(90.0);
                            ui.allocate_ui(Vec2::new(info_w, 22.0), |ui| {
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(
                                        Vec2::new(16.0, 16.0),
                                        egui::Sense::hover(),
                                    );
                                    paint_folder_icon(ui.painter(), r, palette.warning, palette.border);
                                    ui.add(egui::Label::new(&share.name).truncate());
                                    if share.is_admin_share {
                                        ui.label(
                                            RichText::new(tr(lang, "net.admin_share"))
                                                .small()
                                                .color(palette.warning),
                                        );
                                    }
                                });
                            });
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if modern_button_small(
                                    ui,
                                    tr(lang, "net.map_this_share"),
                                    ButtonVariant::Secondary,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    state.protocol = RemoteProtocol::Smb;
                                    state.host = share.unc_path.clone();
                                    state.active_tab = NetworkHubTab::Connect;
                                }
                                if modern_button_small(
                                    ui,
                                    tr(lang, "action.open"),
                                    ButtonVariant::SubtleAccent,
                                    true,
                                    palette,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::Navigate {
                                        pane_id: snap.active_pane,
                                        path: PathBuf::from(&share.unc_path),
                                    });
                                    *close_now = true;
                                }
                            });
                        });
                        cols[1].add_space(2.0);
                    }
                }
            }
        });
    });

    if !wsl_distros.is_empty() {
        ui.add_space(10.0);
        full_width_card(ui, Some(tr(lang, "thispc.wsl_distros")), palette, |ui| {
            for distro in wsl_distros {
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(16.0, 16.0), egui::Sense::hover());
                    paint_linux_icon(ui.painter(), r, palette.success);
                    ui.label(RichText::new(&distro.name).strong());
                    if distro.is_default {
                        ui.label(
                            RichText::new(tr(lang, "network.wsl_default"))
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                    ui.label(
                        RichText::new(distro.unc_path.display().to_string())
                            .small()
                            .color(palette.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if modern_button_small(
                            ui,
                            tr(lang, "action.open"),
                            ButtonVariant::SubtleAccent,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::Navigate {
                                pane_id: snap.active_pane,
                                path: distro.unc_path.clone(),
                            });
                            *close_now = true;
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
    }
}

fn render_remote_browser_modal(
    ctx: &egui::Context,
    snap: &UiContextSnapshot<'_>,
    actions: &mut Vec<UiAction>,
    close_now: &mut bool,
) {
    let palette = snap.palette;
    let lang = snap.lang;
    let screen = ctx.screen_rect();
    let modal_w = 780.0_f32.min((screen.width() - 32.0).max(520.0));
    let modal_h = 560.0_f32.min((screen.height() - 40.0).max(380.0));
    let scroll_max_h = (modal_h - 246.0).max(160.0);
    let pending_del_id = Id::new("velofm_remote_pending_delete");
    let mut pending_del: Option<String> = ctx.data(|d| d.get_temp::<Option<String>>(pending_del_id)).flatten();

    let mut state = shared_state(ctx)
        .lock()
        .map(|s| s.remote_browser.clone())
        .unwrap_or_default();

    let title = if state.name.is_empty() {
        tr(lang, "net.remote_browser_title").to_string()
    } else {
        format!("{} — {}", tr(lang, "net.remote_browser_title"), state.name)
    };
    let sub = format!("{} {}:{}", state.protocol.badge(), state.host, state.port);

    let mut open = true;
    egui::Window::new(title.clone())
        .id(Id::new("velofm_modal_remote_browser"))
        .open(&mut open)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(modern_modal_frame(ctx, palette))
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            let proto_sftp = state.protocol == RemoteProtocol::Sftp;
            let ssh_host = state.host.clone();
            let ssh_port = state.port;
            let ssh_user = state.username.clone();
            modal_hero_header(
                ui,
                &title,
                Some(&sub),
                |painter, r, col| {
                    paint_server_icon(painter, r, col, palette);
                },
                |ui| {
                    if proto_sftp
                        && modern_button_small(
                            ui,
                            tr(lang, "net.open_ssh"),
                            ButtonVariant::SubtleAccent,
                            true,
                            palette,
                        )
                        .clicked()
                    {
                        actions.push(UiAction::OpenSshTerminal {
                            host: ssh_host,
                            port: ssh_port,
                            username: ssh_user,
                        });
                    }
                },
                palette,
                close_now,
            );

            egui::Frame::new()
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width((modal_w - 36.0).max(260.0));

                    ui.horizontal(|ui| {
                        if modern_button_small(ui, "..", ButtonVariant::Secondary, true, palette)
                            .clicked()
                        {
                            let parent = state
                                .current_dir
                                .trim_end_matches('/')
                                .rsplit_once('/')
                                .map(|(p, _)| if p.is_empty() { "/" } else { p })
                                .unwrap_or("/");
                            actions.push(UiAction::RemoteNavigate(parent.to_string()));
                        }

                        let input_w = (ui.available_width() - 108.0).max(180.0);
                        let path_resp = modern_text_edit(
                            ui,
                            &mut state.path_input,
                            "/",
                            input_w,
                            false,
                            palette,
                        );
                        if path_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            actions.push(UiAction::RemoteNavigate(
                                state.path_input.trim().to_string(),
                            ));
                        }

                        if modern_button_small(
                            ui,
                            tr(lang, "nav.refresh"),
                            ButtonVariant::Secondary,
                            true,
                            palette,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::RemoteRefresh);
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        modern_text_edit(
                            ui,
                            &mut state.new_folder_name,
                            tr(lang, "action.new_folder"),
                            210.0,
                            false,
                            palette,
                        );
                        if modern_button_small(
                            ui,
                            tr(lang, "modal.create"),
                            ButtonVariant::Secondary,
                            !state.new_folder_name.trim().is_empty(),
                            palette,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::RemoteMkdir(
                                state.new_folder_name.trim().to_string(),
                            ));
                            state.new_folder_name.clear();
                        }

                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if modern_button_small(
                                ui,
                                tr(lang, "net.upload_selected"),
                                ButtonVariant::Primary,
                                true,
                                palette,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::RemoteUploadSelected(snap.active_pane));
                            }
                            if state.loading {
                                ui.spinner();
                            }
                        });
                    });

                    if let Some(err) = &state.error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(err).small().color(palette.error));
                    }

                    ui.add_space(10.0);
                    full_width_card(ui, None, palette, |ui| {
                        ScrollArea::vertical()
                            .id_salt("velofm_remote_browser_entries")
                            .max_height(scroll_max_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                for entry in &state.entries {
                                    let is_selected =
                                        state.selected.as_deref() == Some(entry.full_path.as_str());
                                    let is_confirming_del =
                                        pending_del.as_deref() == Some(entry.full_path.as_str());
                                    let row = ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(
                                            Vec2::splat(14.0),
                                            egui::Sense::hover(),
                                        );
                                        if entry.is_dir {
                                            paint_folder_icon(
                                                ui.painter(),
                                                ir,
                                                palette.warning,
                                                palette.border,
                                            );
                                        }
                                        if ui.selectable_label(is_selected, &entry.name).clicked() {
                                            state.selected = Some(entry.full_path.clone());
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if is_confirming_del {
                                                    if modern_button_small(
                                                        ui,
                                                        tr(lang, "modal.cancel"),
                                                        ButtonVariant::Ghost,
                                                        true,
                                                        palette,
                                                    )
                                                    .clicked()
                                                    {
                                                        pending_del = None;
                                                    }
                                                    if modern_button_small(
                                                        ui,
                                                        tr(lang, "modal.confirm"),
                                                        ButtonVariant::Danger,
                                                        true,
                                                        palette,
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::RemoteDelete {
                                                            remote_path: entry.full_path.clone(),
                                                            is_dir: entry.is_dir,
                                                        });
                                                        pending_del = None;
                                                    }
                                                    ui.label(
                                                        RichText::new(tr(lang, "net.confirm_delete"))
                                                            .small()
                                                            .color(palette.warning),
                                                    );
                                                } else if modern_button_small(
                                                    ui,
                                                    tr(lang, "action.delete"),
                                                    ButtonVariant::Danger,
                                                    true,
                                                    palette,
                                                )
                                                .clicked()
                                                {
                                                    pending_del = Some(entry.full_path.clone());
                                                }
                                                if entry.is_dir {
                                                    if modern_button_small(
                                                        ui,
                                                        tr(lang, "action.open"),
                                                        ButtonVariant::SubtleAccent,
                                                        true,
                                                        palette,
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::RemoteNavigate(
                                                            entry.full_path.clone(),
                                                        ));
                                                    }
                                                } else if modern_button_small(
                                                    ui,
                                                    tr(lang, "net.download_here"),
                                                    ButtonVariant::Primary,
                                                    true,
                                                    palette,
                                                )
                                                .clicked()
                                                {
                                                    actions.push(UiAction::RemoteDownload {
                                                        remote_file: entry.full_path.clone(),
                                                        name: entry.name.clone(),
                                                    });
                                                }
                                                if !entry.is_dir {
                                                    ui.label(
                                                        RichText::new(format_bytes(entry.size))
                                                            .small()
                                                            .color(palette.text_muted),
                                                    );
                                                }
                                                if !entry.modified.is_empty() {
                                                    ui.label(
                                                        RichText::new(&entry.modified)
                                                            .small()
                                                            .color(palette.text_secondary),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                    if entry.is_dir && row.response.double_clicked() {
                                        actions.push(UiAction::RemoteNavigate(
                                            entry.full_path.clone(),
                                        ));
                                    }
                                }
                                if state.entries.is_empty() && !state.loading {
                                    ui.label(
                                        RichText::new(tr(lang, "status.empty_dir"))
                                            .color(palette.text_muted),
                                    );
                                }
                            });
                    });
                });

            modal_footer_bar(
                ui,
                palette,
                |_| {},
                |ui| {
                    if modern_button(
                        ui,
                        tr(lang, "modal.close"),
                        ButtonVariant::Primary,
                        true,
                        palette,
                    )
                    .clicked()
                    {
                        *close_now = true;
                    }
                },
            );
        });

    if !open {
        *close_now = true;
    }

    if let Ok(mut s) = shared_state(ctx).lock() {
        s.remote_browser = state;
    }
    ctx.data_mut(|d| d.insert_temp(pending_del_id, pending_del));
}

