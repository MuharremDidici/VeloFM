use crate::model::{
    shortcut_for_id, tr, tr_fmt, ActiveTool, GroupBy, Language, SortColumn, ThemeKind, UiDensity,
    ViewMode,
};
use crate::ui::icons::{
    paint_folder_icon, paint_nav_icon, paint_palette_icon, paint_search_icon, paint_tools_icon,
    paint_view_icon, paint_workspace_icon, NavIconKind, ViewIconKind,
};
use crate::ui::theme::with_alpha;
use crate::ui::widgets::{modern_button_small, ButtonVariant};
use crate::ui::{ActiveModal, NetworkHubTab, PowerToolState, UiAction, UiContextSnapshot};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, Vec2,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    static PALETTE_MATCHER: RefCell<Matcher> = RefCell::new(Matcher::new(Config::DEFAULT));
}

struct PaletteCommand {
    category: &'static str,
    label: String,
    shortcut: &'static str,
    haystack: String,
    action: UiAction,
}

struct CachedCommandCatalog {
    lang: Language,
    active_pane: usize,
    commands: Vec<PaletteCommand>,
}

#[derive(Clone, Default)]
struct PaletteScrollState {
    is_open: bool,
    last_query: String,
}

fn reg_shortcut(id: &str, slash_part: Option<usize>) -> &'static str {
    let raw = shortcut_for_id(id).unwrap_or("");
    let Some(idx) = slash_part else {
        return raw;
    };
    raw.split('/').nth(idx).map(str::trim).unwrap_or(raw)
}

fn make_cmd(
    category: &'static str,
    label: String,
    keywords: &str,
    shortcut: &'static str,
    action: UiAction,
) -> PaletteCommand {
    let haystack = format!("{category} {label} {keywords}");
    PaletteCommand {
        category,
        label,
        shortcut,
        haystack,
        action,
    }
}

fn build_commands(lang: Language, active_pane: usize) -> Vec<PaletteCommand> {
    let cat_nav = tr(lang, "palette.cat.navigation");
    let cat_file = tr(lang, "palette.cat.file");
    let cat_view = tr(lang, "palette.cat.view");
    let cat_tools = tr(lang, "palette.cat.tools");
    let cat_theme = tr(lang, "palette.cat.theme");
    let cat_ws = tr(lang, "palette.cat.workspace");

    let mut cmds = vec![
        // Navigation
        make_cmd(
            cat_nav,
            tr(lang, "nav.this_pc").to_string(),
            "this pc computer drives wsl bu bilgisayar suruculer",
            reg_shortcut("this_pc", None),
            UiAction::OpenThisPc(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "nav.back").to_string(),
            "back history previous geri",
            reg_shortcut("nav_back", Some(0)),
            UiAction::NavigateBack(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "nav.forward").to_string(),
            "forward history next ileri",
            reg_shortcut("nav_forward", None),
            UiAction::NavigateForward(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "nav.up").to_string(),
            "up parent directory ust klasor",
            reg_shortcut("nav_up", None),
            UiAction::NavigateUp(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "nav.refresh").to_string(),
            "refresh reload yenile",
            reg_shortcut("refresh", None),
            UiAction::RefreshPane(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "palette.focus_left").to_string(),
            "focus left pane sol panel",
            "",
            UiAction::FocusPane(0),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "palette.focus_right").to_string(),
            "focus right pane sag panel",
            "",
            UiAction::FocusPane(1),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "shortcut.switch_pane").to_string(),
            "switch pane toggle diger panel gec",
            "Tab",
            UiAction::FocusPane(1 - active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "tab.new").to_string(),
            "new tab sekme",
            reg_shortcut("new_tab", None),
            UiAction::NewTab(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "tab.close").to_string(),
            "close tab sekme kapat",
            reg_shortcut("close_tab", None),
            UiAction::CloseActiveTab(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "tab.next").to_string(),
            "next tab sekme sonraki",
            reg_shortcut("cycle_tabs", Some(0)),
            UiAction::NextTab(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "tab.prev").to_string(),
            "previous tab sekme onceki",
            reg_shortcut("cycle_tabs", Some(1)),
            UiAction::PrevTab(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "tab.reopen").to_string(),
            "reopen closed tab geri ac",
            reg_shortcut("reopen_tab", None),
            UiAction::ReopenClosedTab(active_pane),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "tool.quick_jump").to_string(),
            "quick jump recent folder teleporter hizli gecis",
            reg_shortcut("quick_jump", None),
            UiAction::OpenTool(ActiveTool::QuickJump),
        ),
        make_cmd(
            cat_nav,
            tr(lang, "sidebar.recycle_bin").to_string(),
            "recycle bin trash cop kutusu",
            "",
            UiAction::OpenRecycleBin,
        ),
        make_cmd(
            cat_file,
            tr(lang, "sidebar.empty_recycle_bin").to_string(),
            "empty recycle bin trash bosalt",
            "",
            UiAction::EmptyRecycleBin,
        ),
        // View & Sort
        make_cmd(
            cat_view,
            tr(lang, "action.dual_pane").to_string(),
            "dual pane split commander cift panel",
            reg_shortcut("dual_pane", None),
            UiAction::ToggleDualPane,
        ),
        make_cmd(
            cat_view,
            tr(lang, "action.preview").to_string(),
            "preview pane onizleme paneli",
            reg_shortcut("preview", None),
            UiAction::TogglePreview,
        ),
        make_cmd(
            cat_view,
            tr(lang, "action.quick_look").to_string(),
            "quick look preview hizli bakis",
            reg_shortcut("quick_look", None),
            UiAction::ToggleQuickLook(None),
        ),
        make_cmd(
            cat_view,
            tr(lang, "action.hidden_files").to_string(),
            "hidden system files gizli dosyalar",
            reg_shortcut("toggle_hidden", None),
            UiAction::ToggleHidden,
        ),
        make_cmd(
            cat_view,
            tr(lang, "action.extensions").to_string(),
            "file extensions uzantilar",
            "",
            UiAction::ToggleExtensions,
        ),
        make_cmd(
            cat_view,
            tr(lang, "settings.folders_first").to_string(),
            "folders first sort klasorler once",
            "",
            UiAction::ToggleFoldersFirst,
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_view"), tr(lang, "view.details")),
            "view details table ayrintilar",
            "Ctrl+1",
            UiAction::SetViewMode {
                pane_id: active_pane,
                mode: ViewMode::Details,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_view"), tr(lang, "view.grid")),
            "view grid icons izgara",
            "Ctrl+2",
            UiAction::SetViewMode {
                pane_id: active_pane,
                mode: ViewMode::Grid,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_view"), tr(lang, "view.compact")),
            "view compact list kompakt",
            "Ctrl+3",
            UiAction::SetViewMode {
                pane_id: active_pane,
                mode: ViewMode::CompactList,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_sort_col"), tr(lang, "col.name")),
            "sort name ad",
            "",
            UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Name,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_sort_col"), tr(lang, "col.size")),
            "sort size boyut",
            "",
            UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Size,
            },
        ),
        make_cmd(
            cat_view,
            format!(
                "{} — {}",
                tr(lang, "settings.default_sort_col"),
                tr(lang, "col.modified")
            ),
            "sort date modified tarih",
            "",
            UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Modified,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_sort_col"), tr(lang, "col.type")),
            "sort type tur",
            "",
            UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Type,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "settings.default_sort_col"), tr(lang, "col.ext")),
            "sort extension uzanti",
            "",
            UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Extension,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "group.label"), tr(lang, "group.none")),
            "group none clear gruplama yok",
            "",
            UiAction::SetGroupBy {
                pane_id: active_pane,
                group_by: GroupBy::None,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "group.label"), tr(lang, "group.type")),
            "group type kind tur",
            "",
            UiAction::SetGroupBy {
                pane_id: active_pane,
                group_by: GroupBy::Type,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "group.label"), tr(lang, "group.date")),
            "group date modified tarih",
            "",
            UiAction::SetGroupBy {
                pane_id: active_pane,
                group_by: GroupBy::DateModified,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "group.label"), tr(lang, "group.size")),
            "group size boyut",
            "",
            UiAction::SetGroupBy {
                pane_id: active_pane,
                group_by: GroupBy::Size,
            },
        ),
        make_cmd(
            cat_view,
            format!("{} — {}", tr(lang, "group.label"), tr(lang, "group.name")),
            "group name ad",
            "",
            UiAction::SetGroupBy {
                pane_id: active_pane,
                group_by: GroupBy::Name,
            },
        ),
        // File Operations & Clipboard
        make_cmd(
            cat_file,
            tr(lang, "action.new_folder").to_string(),
            "mkdir new folder yeni klasor",
            reg_shortcut("new_folder", None),
            UiAction::RequestNewFolder(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.new_file").to_string(),
            "new file touch yeni dosya",
            reg_shortcut("new_file", None),
            UiAction::RequestNewFile(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.copy").to_string(),
            "copy clipboard kopyala",
            reg_shortcut("clipboard_ops", Some(0)),
            UiAction::CopySelected(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.cut").to_string(),
            "cut move clipboard kes",
            reg_shortcut("clipboard_ops", Some(1)),
            UiAction::CutSelected(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.paste").to_string(),
            "paste clipboard yapistir",
            reg_shortcut("clipboard_ops", Some(2)),
            UiAction::PasteInto(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.copy_to_other").to_string(),
            "copy other pane dual kopyala",
            reg_shortcut("pane_transfer", Some(0)),
            UiAction::CopyToOtherPane,
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.move_to_other").to_string(),
            "move other pane dual tasi",
            reg_shortcut("pane_transfer", Some(1)),
            UiAction::MoveToOtherPane,
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.select_all").to_string(),
            "select all tumunu sec",
            reg_shortcut("select_all", None),
            UiAction::SelectAll(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.invert_selection").to_string(),
            "invert selection secimi tersine cevir",
            reg_shortcut("invert_selection", None),
            UiAction::InvertSelection(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.clear_selection").to_string(),
            "clear deselect none secim",
            reg_shortcut("clear_or_close", None),
            UiAction::ClearSelection(active_pane),
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.clear_filter").to_string(),
            "clear filter reset filtre",
            reg_shortcut("clear_or_close", None),
            UiAction::SetFilter {
                pane_id: active_pane,
                text: String::new(),
            },
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.undo").to_string(),
            "undo revert history geri al",
            reg_shortcut("undo_redo", Some(0)),
            UiAction::Undo,
        ),
        make_cmd(
            cat_file,
            tr(lang, "action.redo").to_string(),
            "redo history yinele",
            reg_shortcut("undo_redo", Some(1)),
            UiAction::Redo,
        ),
        // Power Tools & Terminal
        make_cmd(
            cat_tools,
            tr(lang, "tool.search").to_string(),
            "deep search grep content regex arama",
            reg_shortcut("deep_search", None),
            UiAction::OpenTool(ActiveTool::Search),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.treemap").to_string(),
            "disk usage treemap space size analiz",
            "",
            UiAction::OpenTool(ActiveTool::Treemap),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.batch_rename").to_string(),
            "batch rename studio regex template toplu adlandirma",
            reg_shortcut("batch_rename", None),
            UiAction::OpenTool(ActiveTool::BatchRename),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.duplicates").to_string(),
            "duplicate finder blake3 hash yinelenen",
            "",
            UiAction::OpenTool(ActiveTool::Duplicates),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.dir_diff").to_string(),
            "directory diff sync compare karsilastir",
            reg_shortcut("dir_diff", None),
            UiAction::OpenTool(ActiveTool::DirDiff),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.archive").to_string(),
            "zip archive extract create arsiv",
            "",
            UiAction::OpenTool(ActiveTool::Archive),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.shelf").to_string(),
            "staging file shelf basket raf",
            reg_shortcut("toggle_shelf", None),
            UiAction::ShelfToggle,
        ),
        make_cmd(
            cat_tools,
            tr(lang, "tool.folder_sizes").to_string(),
            "folder sizes inline compute klasor boyutlari",
            reg_shortcut("folder_sizes", None),
            UiAction::ComputeFolderSizes(active_pane),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "action.open_terminal").to_string(),
            "terminal powershell console shell drawer",
            reg_shortcut("toggle_terminal", None),
            UiAction::ToggleTerminal,
        ),
        make_cmd(
            cat_tools,
            tr(lang, "net.hub_title").to_string(),
            "network hub remote smb webdav ftp sftp wsl ag uzak",
            reg_shortcut("network_hub", None),
            UiAction::OpenNetworkHub(NetworkHubTab::Connect),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "net.browse_lan").to_string(),
            "browse lan network discovery shares yerelde ag tara",
            "",
            UiAction::OpenNetworkHub(NetworkHubTab::Discover),
        ),
        make_cmd(
            cat_tools,
            tr(lang, "net.windows_wizard").to_string(),
            "windows map network drive wizard sihirbaz",
            "",
            UiAction::OpenWindowsMapDriveDialog,
        ),
        // Density & Language
        make_cmd(
            cat_theme,
            format!(
                "{}: {}",
                tr(lang, "density.label"),
                tr(lang, UiDensity::Compact.i18n_key())
            ),
            "density compact siki",
            "",
            UiAction::SetDensity(UiDensity::Compact),
        ),
        make_cmd(
            cat_theme,
            format!(
                "{}: {}",
                tr(lang, "density.label"),
                tr(lang, UiDensity::Default.i18n_key())
            ),
            "density default varsayilan",
            "",
            UiAction::SetDensity(UiDensity::Default),
        ),
        make_cmd(
            cat_theme,
            format!(
                "{}: {}",
                tr(lang, "density.label"),
                tr(lang, UiDensity::Comfortable.i18n_key())
            ),
            "density comfortable rahat",
            "",
            UiAction::SetDensity(UiDensity::Comfortable),
        ),
        make_cmd(
            cat_theme,
            format!("{}: {}", tr(lang, "lang.label"), Language::En.display_name()),
            "language english dil ingilizce",
            "",
            UiAction::SetLanguage(Language::En),
        ),
        make_cmd(
            cat_theme,
            format!("{}: {}", tr(lang, "lang.label"), Language::Tr.display_name()),
            "language turkish dil turkce",
            "",
            UiAction::SetLanguage(Language::Tr),
        ),
        // Workspace, Settings & Help
        make_cmd(
            cat_ws,
            tr(lang, "sidebar.save_workspace").to_string(),
            "workspace save calisma alani kaydet",
            "",
            UiAction::RequestSaveWorkspace,
        ),
        make_cmd(
            cat_ws,
            tr(lang, "tag.clear").to_string(),
            "filter tag clear etiket temizle",
            "",
            UiAction::FilterByTag(None),
        ),
        make_cmd(
            cat_ws,
            tr(lang, "action.settings").to_string(),
            "settings preferences config ayarlar",
            reg_shortcut("settings", None),
            UiAction::OpenModal(ActiveModal::Settings),
        ),
        make_cmd(
            cat_ws,
            tr(lang, "action.shortcuts").to_string(),
            "keyboard shortcuts help kisayollar",
            reg_shortcut("shortcuts", None),
            UiAction::OpenModal(ActiveModal::Shortcuts),
        ),
        make_cmd(
            cat_ws,
            tr(lang, "settings.set_default_explorer").to_string(),
            "default windows explorer file manager varsayilan gezgin",
            "",
            UiAction::InstallDefaultFileManager,
        ),
        make_cmd(
            cat_ws,
            tr(lang, "settings.restore_explorer").to_string(),
            "restore uninstall windows explorer geri don kaldir",
            "",
            UiAction::UninstallDefaultFileManager,
        ),
        make_cmd(
            cat_ws,
            tr(lang, "update.check_now").to_string(),
            "check for updates version upgrade guncelleme denetle surum",
            "",
            UiAction::CheckForUpdates { manual: true },
        ),
    ];

    for theme in ThemeKind::ALL {
        let tone_kw = if theme == ThemeKind::HighContrast {
            "high contrast accessibility erisilebilirlik"
        } else if theme.is_dark() {
            "dark koyu"
        } else {
            "light acik"
        };
        cmds.push(make_cmd(
            cat_theme,
            format!(
                "{}: {}",
                tr(lang, "theme.label"),
                tr(lang, theme.i18n_key())
            ),
            &format!("theme tema {} {}", tone_kw, tr(lang, theme.i18n_key()).to_lowercase()),
            "",
            UiAction::SetTheme(theme),
        ));
    }

    for style in crate::model::UiStyle::ALL {
        cmds.push(make_cmd(
            cat_theme,
            format!(
                "{}: {}",
                tr(lang, "style.label"),
                tr(lang, style.i18n_key())
            ),
            &format!(
                "style stil design tasarim layout {}",
                tr(lang, style.i18n_key()).to_lowercase()
            ),
            "",
            UiAction::SetUiStyle(style),
        ));
    }

    cmds
}

fn cached_commands(ctx: &egui::Context, lang: Language, active_pane: usize) -> Arc<CachedCommandCatalog> {
    let cache_id = Id::new("velofm_palette_catalog_cache");
    ctx.data_mut(|d| {
        if let Some(existing) = d.get_temp::<Arc<CachedCommandCatalog>>(cache_id) {
            if existing.lang == lang && existing.active_pane == active_pane {
                return existing;
            }
        }
        let fresh = Arc::new(CachedCommandCatalog {
            lang,
            active_pane,
            commands: build_commands(lang, active_pane),
        });
        d.insert_temp(cache_id, Arc::clone(&fresh));
        fresh
    })
}

/// Renders the fuzzy-searchable Command Palette (`Ctrl+P`) with 40+ actions.
pub fn render_command_palette(
    ctx: &egui::Context,
    tools: &mut PowerToolState,
    snap: &UiContextSnapshot<'_>,
) -> Option<UiAction> {
    let palette = snap.palette;
    let lang = snap.lang;
    let catalog = cached_commands(ctx, lang, snap.active_pane);
    let commands = &catalog.commands;

    let scroll_state_id = Id::new("velofm_palette_scroll_state");
    let mut scroll_state = ctx
        .data(|d| d.get_temp::<PaletteScrollState>(scroll_state_id))
        .unwrap_or_default();
    let mut reset_scroll = false;
    if !scroll_state.is_open {
        scroll_state.is_open = true;
        tools.palette_selected = 0;
        reset_scroll = true;
    }
    if scroll_state.last_query != tools.palette_query {
        scroll_state.last_query = tools.palette_query.clone();
        tools.palette_selected = 0;
        reset_scroll = true;
    }

    // Filter & rank using nucleo-matcher over precomputed haystacks
    let query = tools.palette_query.trim();
    let mut ranked: Vec<(usize, u32)> = if query.is_empty() {
        (0..commands.len()).map(|i| (i, 0)).collect()
    } else {
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();
        PALETTE_MATCHER.with(|cell| {
            let mut matcher = cell.borrow_mut();
            let mut out = Vec::new();
            for (idx, cmd) in commands.iter().enumerate() {
                let score = pattern.score(Utf32Str::new(&cmd.haystack, &mut buf), &mut matcher);
                if let Some(s) = score {
                    out.push((idx, s));
                }
            }
            out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            out
        })
    };

    if ranked.is_empty() {
        tools.palette_selected = 0;
    } else if tools.palette_selected >= ranked.len() {
        tools.palette_selected = ranked.len() - 1;
    }

    // Keyboard navigation before rendering
    let (esc_pressed, up_pressed, down_pressed, enter_pressed) = ctx.input(|i| {
        (
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
        )
    });

    if esc_pressed {
        tools.palette_query.clear();
        tools.palette_selected = 0;
        scroll_state.is_open = false;
        scroll_state.last_query.clear();
        ctx.data_mut(|d| d.insert_temp(scroll_state_id, scroll_state));
        return Some(UiAction::CloseTool);
    }
    if up_pressed && !ranked.is_empty() {
        tools.palette_selected = if tools.palette_selected == 0 {
            ranked.len() - 1
        } else {
            tools.palette_selected - 1
        };
    }
    if down_pressed && !ranked.is_empty() {
        tools.palette_selected = (tools.palette_selected + 1) % ranked.len();
    }

    let mut chosen_action: Option<UiAction> = None;
    if enter_pressed && !ranked.is_empty() {
        let cmd_idx = ranked[tools.palette_selected].0;
        chosen_action = Some(commands[cmd_idx].action.clone());
    }

    let screen = ctx.screen_rect();
    let mut backdrop_clicked = false;
    egui::Area::new(Id::new("velofm_palette_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(130));
            if resp.clicked() {
                backdrop_clicked = true;
            }
        });

    if backdrop_clicked {
        tools.palette_query.clear();
        tools.palette_selected = 0;
        scroll_state.is_open = false;
        scroll_state.last_query.clear();
        ctx.data_mut(|d| d.insert_temp(scroll_state_id, scroll_state));
        return Some(UiAction::CloseTool);
    }

    let pointer_moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.5);
    let palette_width = (screen.width() * 0.60).clamp(480.0, 660.0);
    let top_y = (screen.height() * 0.12).max(54.0);

    egui::Area::new(Id::new("velofm_command_palette"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, top_y))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.bg_elevated)
                .stroke(Stroke::new(1.5_f32, palette.accent))
                .corner_radius(CornerRadius::same(palette.card_radius().min(12)))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(palette_width);

                    // Spotlight Search input
                    egui::Frame::new()
                        .fill(palette.bg_secondary)
                        .stroke(Stroke::new(1.2_f32, palette.accent))
                        .corner_radius(CornerRadius::same(palette.input_radius().max(6)))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (sr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_search_icon(ui.painter(), sr, palette.accent);
                                let clear_reserve = if tools.palette_query.is_empty() { 4.0 } else { 26.0 };
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut tools.palette_query)
                                        .id(Id::new("velofm_palette_input"))
                                        .frame(false)
                                        .desired_width((ui.available_width() - clear_reserve).max(120.0))
                                        .hint_text(tr(lang, "palette.placeholder")),
                                );
                                resp.request_focus();
                                if resp.changed() {
                                    tools.palette_selected = 0;
                                    reset_scroll = true;
                                }
                                if !tools.palette_query.is_empty()
                                    && modern_button_small(
                                        ui,
                                        "×",
                                        ButtonVariant::Ghost,
                                        true,
                                        palette,
                                    )
                                    .clicked()
                                {
                                    tools.palette_query.clear();
                                    tools.palette_selected = 0;
                                    reset_scroll = true;
                                }
                            });
                        });

                    ui.add_space(6.0);
                    let match_count = ranked.len();

                    if ranked.is_empty() {
                        ui.add_space(14.0);
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "palette.empty"))
                                    .color(palette.text_muted),
                            );
                        });
                        ui.add_space(14.0);
                    } else {
                        let list_max_h = (screen.height() * 0.46).clamp(240.0, 340.0);
                        let mut scroll = ScrollArea::vertical()
                            .id_salt("velofm_palette_scroll")
                            .max_height(list_max_h)
                            .auto_shrink([false, true]);
                        if reset_scroll {
                            scroll = scroll.vertical_scroll_offset(0.0);
                        }
                        let cat_nav_s = tr(lang, "palette.cat.navigation");
                        let cat_file_s = tr(lang, "palette.cat.file");
                        let cat_view_s = tr(lang, "palette.cat.view");
                        let cat_tools_s = tr(lang, "palette.cat.tools");
                        let cat_theme_s = tr(lang, "palette.cat.theme");
                        scroll.show(ui, |ui| {
                            for (row_idx, (cmd_idx, _score)) in ranked.drain(..).enumerate() {
                                let cmd = &commands[cmd_idx];
                                let is_selected = row_idx == tools.palette_selected;
                                let row_bg = if is_selected {
                                    palette.bg_selected
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let cat_col = if cmd.category == cat_nav_s {
                                    palette.info
                                } else if cmd.category == cat_file_s {
                                    palette.success
                                } else if cmd.category == cat_view_s {
                                    palette.accent
                                } else if cmd.category == cat_tools_s {
                                    palette.warning
                                } else if cmd.category == cat_theme_s {
                                    Color32::from_rgb(0xBC, 0x8C, 0xFF)
                                } else {
                                    palette.text_secondary
                                };

                                let resp = egui::Frame::new()
                                    .fill(row_bg)
                                    .stroke(if is_selected {
                                        Stroke::new(1.0_f32, with_alpha(palette.accent, 110))
                                    } else {
                                        Stroke::NONE
                                    })
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(palette_width - 22.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 7.0;
                                            let (ir, _) = ui.allocate_exact_size(
                                                Vec2::splat(13.0),
                                                Sense::hover(),
                                            );
                                            if cmd.category == cat_nav_s {
                                                paint_nav_icon(
                                                    ui.painter(),
                                                    ir,
                                                    NavIconKind::Forward,
                                                    cat_col,
                                                );
                                            } else if cmd.category == cat_file_s {
                                                paint_folder_icon(
                                                    ui.painter(),
                                                    ir,
                                                    cat_col,
                                                    palette.border,
                                                );
                                            } else if cmd.category == cat_view_s {
                                                paint_view_icon(
                                                    ui.painter(),
                                                    ir,
                                                    ViewIconKind::Grid,
                                                    cat_col,
                                                );
                                            } else if cmd.category == cat_tools_s {
                                                paint_tools_icon(ui.painter(), ir, cat_col);
                                            } else if cmd.category == cat_theme_s {
                                                paint_palette_icon(ui.painter(), ir, cat_col);
                                            } else {
                                                paint_workspace_icon(ui.painter(), ir, cat_col);
                                            }

                                            // Color-coded 98px category pill
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(98.0, 20.0),
                                                Layout::centered_and_justified(
                                                    egui::Direction::LeftToRight,
                                                ),
                                                |ui| {
                                                    egui::Frame::new()
                                                        .fill(with_alpha(cat_col, 24))
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            with_alpha(cat_col, 80),
                                                        ))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(Margin::symmetric(5, 1))
                                                        .show(ui, |ui| {
                                                            ui.set_width(92.0);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(cmd.category)
                                                                        .small()
                                                                        .strong()
                                                                        .color(cat_col),
                                                                )
                                                                .truncate()
                                                                .selectable(false),
                                                            );
                                                        });
                                                },
                                            );

                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&cmd.label).color(
                                                        if is_selected {
                                                            palette.text_primary
                                                        } else {
                                                            palette.text_secondary
                                                        },
                                                    ),
                                                )
                                                .truncate()
                                                .selectable(false),
                                            );

                                            if !cmd.shortcut.is_empty() {
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        egui::Frame::new()
                                                            .fill(palette.bg_primary)
                                                            .stroke(Stroke::new(
                                                                1.0_f32,
                                                                palette.border,
                                                            ))
                                                            .corner_radius(CornerRadius::same(4))
                                                            .inner_margin(Margin::symmetric(6, 1))
                                                            .show(ui, |ui| {
                                                                ui.label(
                                                                    RichText::new(cmd.shortcut)
                                                                        .small()
                                                                        .monospace()
                                                                        .color(palette.text_muted),
                                                                );
                                                            });
                                                    },
                                                );
                                            }
                                        });
                                    })
                                    .response
                                    .interact(Sense::click())
                                    .on_hover_cursor(CursorIcon::PointingHand);

                                if is_selected && (up_pressed || down_pressed) {
                                    resp.scroll_to_me(Some(Align::Center));
                                }
                                if resp.hovered() && pointer_moved {
                                    tools.palette_selected = row_idx;
                                }
                                if resp.clicked() {
                                    chosen_action = Some(cmd.action.clone());
                                }
                            }
                        });
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr(lang, "palette.hint")).small().color(palette.text_muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let cnt_s = match_count.to_string();
                            ui.label(
                                RichText::new(tr_fmt(lang, "palette.matches", &[("count", &cnt_s)]))
                                    .small()
                                    .color(palette.text_muted),
                            );
                        });
                    });
                });
        });

    if let Some(action) = chosen_action {
        tools.palette_query.clear();
        tools.palette_selected = 0;
        scroll_state.is_open = false;
        scroll_state.last_query.clear();
        ctx.data_mut(|d| d.insert_temp(scroll_state_id, scroll_state));
        if !matches!(action, UiAction::OpenTool(_)) {
            tools.active_tool = None;
        }
        return Some(action);
    }

    ctx.data_mut(|d| d.insert_temp(scroll_state_id, scroll_state));
    None
}
