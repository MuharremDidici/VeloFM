use crate::model::{
    tr, ActiveTool, Language, SortColumn, ThemeKind, UiDensity, ViewMode,
};
use crate::ui::{ActiveModal, PowerToolState, UiAction, UiContextSnapshot};
use egui::{Color32, CornerRadius, Id, Key, Margin, RichText, ScrollArea, Stroke, Vec2};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::cell::RefCell;

thread_local! {
    static PALETTE_MATCHER: RefCell<Matcher> = RefCell::new(Matcher::new(Config::DEFAULT));
}

struct PaletteCommand {
    category: &'static str,
    label: String,
    keywords: &'static str,
    shortcut: &'static str,
    action: UiAction,
}

fn l10n(lang: Language, en: &'static str, tr_text: &'static str) -> &'static str {
    match lang {
        Language::En => en,
        Language::Tr => tr_text,
    }
}

fn build_commands(lang: Language, active_pane: usize) -> Vec<PaletteCommand> {
    let cat_nav = tr(lang, "palette.cat.navigation");
    let cat_file = tr(lang, "palette.cat.file");
    let cat_view = tr(lang, "palette.cat.view");
    let cat_tools = tr(lang, "palette.cat.tools");
    let cat_theme = tr(lang, "palette.cat.theme");
    let cat_ws = tr(lang, "palette.cat.workspace");

    vec![
        // Navigation (6)
        PaletteCommand {
            category: cat_nav,
            label: tr(lang, "nav.back").to_string(),
            keywords: "back history previous geri",
            shortcut: "Alt+Left",
            action: UiAction::NavigateBack(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: tr(lang, "nav.forward").to_string(),
            keywords: "forward history next ileri",
            shortcut: "Alt+Right",
            action: UiAction::NavigateForward(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: tr(lang, "nav.up").to_string(),
            keywords: "up parent directory ust klasor",
            shortcut: "Alt+Up",
            action: UiAction::NavigateUp(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: tr(lang, "nav.refresh").to_string(),
            keywords: "refresh reload yenile",
            shortcut: "Ctrl+R",
            action: UiAction::RefreshPane(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Focus Left Pane", "Sol Panele Odaklan").to_string(),
            keywords: "focus left pane sol panel",
            shortcut: "Tab",
            action: UiAction::FocusPane(0),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Focus Right Pane", "Sağ Panele Odaklan").to_string(),
            keywords: "focus right pane sag panel",
            shortcut: "Tab",
            action: UiAction::FocusPane(1),
        },
        // Tabs (2)
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "New Tab", "Yeni Sekme").to_string(),
            keywords: "new tab sekme",
            shortcut: "Ctrl+T",
            action: UiAction::NewTab(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Close Active Tab", "Etkin Sekmeyi Kapat").to_string(),
            keywords: "close tab sekme kapat",
            shortcut: "Ctrl+W",
            action: UiAction::CloseActiveTab(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Next Tab", "Sonraki Sekme").to_string(),
            keywords: "next tab sekme sonraki",
            shortcut: "Ctrl+Tab",
            action: UiAction::NextTab(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Previous Tab", "Önceki Sekme").to_string(),
            keywords: "previous tab sekme onceki",
            shortcut: "Ctrl+Shift+Tab",
            action: UiAction::PrevTab(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Reopen Closed Tab", "Kapatılan Sekmeyi Aç").to_string(),
            keywords: "reopen closed tab geri ac",
            shortcut: "Ctrl+Shift+T",
            action: UiAction::ReopenClosedTab(active_pane),
        },
        PaletteCommand {
            category: cat_nav,
            label: l10n(lang, "Open Recycle Bin", "Geri Dönüşüm Kutusunu Aç").to_string(),
            keywords: "recycle bin trash cop kutusu",
            shortcut: "",
            action: UiAction::OpenRecycleBin,
        },
        PaletteCommand {
            category: cat_file,
            label: l10n(lang, "Empty Recycle Bin", "Geri Dönüşüm Kutusunu Boşalt").to_string(),
            keywords: "empty recycle bin trash bosalt",
            shortcut: "",
            action: UiAction::EmptyRecycleBin,
        },
        // View & Sort (12)
        PaletteCommand {
            category: cat_view,
            label: format!("{}: {}", tr(lang, "action.dual_pane"), l10n(lang, "Toggle", "Aç/Kapat")),
            keywords: "dual pane split commander cift panel",
            shortcut: "F3 / Ctrl+\\",
            action: UiAction::ToggleDualPane,
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{}: {}", tr(lang, "action.preview"), l10n(lang, "Toggle", "Aç/Kapat")),
            keywords: "preview pane onizleme paneli",
            shortcut: "Alt+P",
            action: UiAction::TogglePreview,
        },
        PaletteCommand {
            category: cat_view,
            label: tr(lang, "action.quick_look").to_string(),
            keywords: "quick look preview hizli bakis",
            shortcut: "Space",
            action: UiAction::ToggleQuickLook(None),
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{}: {}", tr(lang, "action.hidden_files"), l10n(lang, "Toggle", "Aç/Kapat")),
            keywords: "hidden system files gizli dosyalar",
            shortcut: "Ctrl+H",
            action: UiAction::ToggleHidden,
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{}: {}", tr(lang, "action.extensions"), l10n(lang, "Toggle", "Aç/Kapat")),
            keywords: "file extensions uzantilar",
            shortcut: "",
            action: UiAction::ToggleExtensions,
        },
        PaletteCommand {
            category: cat_view,
            label: tr(lang, "settings.folders_first").to_string(),
            keywords: "folders first sort klasorler once",
            shortcut: "",
            action: UiAction::ToggleFoldersFirst,
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "View Mode", "Görünüm"), tr(lang, "view.details")),
            keywords: "view details table ayrintilar",
            shortcut: "Ctrl+1",
            action: UiAction::SetViewMode {
                pane_id: active_pane,
                mode: ViewMode::Details,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "View Mode", "Görünüm"), tr(lang, "view.grid")),
            keywords: "view grid icons izgara",
            shortcut: "Ctrl+2",
            action: UiAction::SetViewMode {
                pane_id: active_pane,
                mode: ViewMode::Grid,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "View Mode", "Görünüm"), tr(lang, "view.compact")),
            keywords: "view compact list kompakt",
            shortcut: "Ctrl+3",
            action: UiAction::SetViewMode {
                pane_id: active_pane,
                mode: ViewMode::CompactList,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "Sort by", "Sırala"), tr(lang, "col.name")),
            keywords: "sort name ad",
            shortcut: "",
            action: UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Name,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "Sort by", "Sırala"), tr(lang, "col.size")),
            keywords: "sort size boyut",
            shortcut: "",
            action: UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Size,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "Sort by", "Sırala"), tr(lang, "col.modified")),
            keywords: "sort date modified tarih",
            shortcut: "",
            action: UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Modified,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "Sort by", "Sırala"), tr(lang, "col.type")),
            keywords: "sort type tur",
            shortcut: "",
            action: UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Type,
            },
        },
        PaletteCommand {
            category: cat_view,
            label: format!("{} — {}", l10n(lang, "Sort by", "Sırala"), tr(lang, "col.ext")),
            keywords: "sort extension uzanti",
            shortcut: "",
            action: UiAction::SetSort {
                pane_id: active_pane,
                col: SortColumn::Extension,
            },
        },
        // File Operations & Clipboard (12)
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.new_folder").to_string(),
            keywords: "mkdir new folder yeni klasor",
            shortcut: "Ctrl+Shift+N",
            action: UiAction::RequestNewFolder(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.new_file").to_string(),
            keywords: "new file touch yeni dosya",
            shortcut: "Ctrl+Alt+N",
            action: UiAction::RequestNewFile(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.copy").to_string(),
            keywords: "copy clipboard kopyala",
            shortcut: "Ctrl+C",
            action: UiAction::CopySelected(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.cut").to_string(),
            keywords: "cut move clipboard kes",
            shortcut: "Ctrl+X",
            action: UiAction::CutSelected(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.paste").to_string(),
            keywords: "paste clipboard yapistir",
            shortcut: "Ctrl+V",
            action: UiAction::PasteInto(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.copy_to_other").to_string(),
            keywords: "copy other pane dual kopyala",
            shortcut: "F5",
            action: UiAction::CopyToOtherPane,
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.move_to_other").to_string(),
            keywords: "move other pane dual tasi",
            shortcut: "Shift+F6",
            action: UiAction::MoveToOtherPane,
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.select_all").to_string(),
            keywords: "select all tumunu sec",
            shortcut: "Ctrl+A",
            action: UiAction::SelectAll(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: l10n(lang, "Clear Selection", "Seçimi Temizle").to_string(),
            keywords: "clear deselect none secim",
            shortcut: "Esc",
            action: UiAction::ClearSelection(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: l10n(lang, "Clear Inline Filter", "Satır İçi Filtreyi Temizle").to_string(),
            keywords: "clear filter reset filtre",
            shortcut: "Esc",
            action: UiAction::SetFilter {
                pane_id: active_pane,
                text: String::new(),
            },
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.undo").to_string(),
            keywords: "undo revert history geri al",
            shortcut: "Ctrl+Z",
            action: UiAction::Undo,
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.redo").to_string(),
            keywords: "redo history yinele",
            shortcut: "Ctrl+Y",
            action: UiAction::Redo,
        },
        // Power Tools & Terminal (7)
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.search").to_string(),
            keywords: "deep search grep content regex arama",
            shortcut: "Ctrl+Shift+F",
            action: UiAction::OpenTool(ActiveTool::Search),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.treemap").to_string(),
            keywords: "disk usage treemap space size analiz",
            shortcut: "",
            action: UiAction::OpenTool(ActiveTool::Treemap),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.batch_rename").to_string(),
            keywords: "batch rename studio regex template toplu adlandirma",
            shortcut: "Ctrl+M",
            action: UiAction::OpenTool(ActiveTool::BatchRename),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.duplicates").to_string(),
            keywords: "duplicate finder blake3 hash yinelenen",
            shortcut: "",
            action: UiAction::OpenTool(ActiveTool::Duplicates),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.dir_diff").to_string(),
            keywords: "directory diff sync compare karsilastir",
            shortcut: "Ctrl+D",
            action: UiAction::OpenTool(ActiveTool::DirDiff),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.archive").to_string(),
            keywords: "zip archive extract create arsiv",
            shortcut: "",
            action: UiAction::OpenTool(ActiveTool::Archive),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "action.open_terminal").to_string(),
            keywords: "terminal powershell console shell drawer",
            shortcut: "Ctrl+`",
            action: UiAction::ToggleTerminal,
        },
        // Themes (5)
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "theme.label"), tr(lang, ThemeKind::ObsidianDark.i18n_key())),
            keywords: "theme obsidian dark koyu",
            shortcut: "",
            action: UiAction::SetTheme(ThemeKind::ObsidianDark),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "theme.label"), tr(lang, ThemeKind::FluentLight.i18n_key())),
            keywords: "theme fluent light acik",
            shortcut: "",
            action: UiAction::SetTheme(ThemeKind::FluentLight),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "theme.label"), tr(lang, ThemeKind::CatppuccinMocha.i18n_key())),
            keywords: "theme catppuccin mocha",
            shortcut: "",
            action: UiAction::SetTheme(ThemeKind::CatppuccinMocha),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "theme.label"), tr(lang, ThemeKind::Nord.i18n_key())),
            keywords: "theme nord",
            shortcut: "",
            action: UiAction::SetTheme(ThemeKind::Nord),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "theme.label"), tr(lang, ThemeKind::HighContrast.i18n_key())),
            keywords: "theme high contrast yuksek kontrast",
            shortcut: "",
            action: UiAction::SetTheme(ThemeKind::HighContrast),
        },
        // Density & Language (5)
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "density.label"), tr(lang, UiDensity::Compact.i18n_key())),
            keywords: "density compact siki",
            shortcut: "",
            action: UiAction::SetDensity(UiDensity::Compact),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "density.label"), tr(lang, UiDensity::Default.i18n_key())),
            keywords: "density default varsayilan",
            shortcut: "",
            action: UiAction::SetDensity(UiDensity::Default),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: {}", tr(lang, "density.label"), tr(lang, UiDensity::Comfortable.i18n_key())),
            keywords: "density comfortable rahat",
            shortcut: "",
            action: UiAction::SetDensity(UiDensity::Comfortable),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: English", tr(lang, "lang.label")),
            keywords: "language english dil ingilizce",
            shortcut: "",
            action: UiAction::SetLanguage(Language::En),
        },
        PaletteCommand {
            category: cat_theme,
            label: format!("{}: Türkçe", tr(lang, "lang.label")),
            keywords: "language turkish dil turkce",
            shortcut: "",
            action: UiAction::SetLanguage(Language::Tr),
        },
        // Workspace, Settings & Help (4)
        PaletteCommand {
            category: cat_ws,
            label: tr(lang, "sidebar.save_workspace").to_string(),
            keywords: "workspace save calisma alani kaydet",
            shortcut: "",
            action: UiAction::RequestSaveWorkspace,
        },
        PaletteCommand {
            category: cat_ws,
            label: tr(lang, "tag.clear").to_string(),
            keywords: "filter tag clear etiket temizle",
            shortcut: "",
            action: UiAction::FilterByTag(None),
        },
        PaletteCommand {
            category: cat_ws,
            label: tr(lang, "action.settings").to_string(),
            keywords: "settings preferences config ayarlar",
            shortcut: "Ctrl+,",
            action: UiAction::OpenModal(ActiveModal::Settings),
        },
        PaletteCommand {
            category: cat_ws,
            label: tr(lang, "action.shortcuts").to_string(),
            keywords: "keyboard shortcuts help kisayollar",
            shortcut: "F1",
            action: UiAction::OpenModal(ActiveModal::Shortcuts),
        },
        PaletteCommand {
            category: cat_ws,
            label: l10n(
                lang,
                "Set VeloFM as Default File Explorer",
                "VeloFM'i Varsayılan Dosya Gezgini Yap",
            )
            .to_string(),
            keywords: "default windows explorer file manager varsayilan gezgin",
            shortcut: "",
            action: UiAction::InstallDefaultFileManager,
        },
        PaletteCommand {
            category: cat_ws,
            label: l10n(
                lang,
                "Restore Windows File Explorer",
                "Windows Dosya Gezgini'ne Geri Dön",
            )
            .to_string(),
            keywords: "restore uninstall windows explorer geri don kaldir",
            shortcut: "",
            action: UiAction::UninstallDefaultFileManager,
        },
        PaletteCommand {
            category: cat_nav,
            label: tr(lang, "tool.quick_jump").to_string(),
            keywords: "quick jump recent folder teleporter hizli gecis",
            shortcut: "Ctrl+G",
            action: UiAction::OpenTool(ActiveTool::QuickJump),
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.shelf").to_string(),
            keywords: "staging file shelf basket raf",
            shortcut: "Ctrl+B",
            action: UiAction::ShelfToggle,
        },
        PaletteCommand {
            category: cat_tools,
            label: tr(lang, "tool.folder_sizes").to_string(),
            keywords: "folder sizes inline compute klasor boyutlari",
            shortcut: "Alt+Shift+S",
            action: UiAction::ComputeFolderSizes(active_pane),
        },
        PaletteCommand {
            category: cat_file,
            label: tr(lang, "action.invert_selection").to_string(),
            keywords: "invert selection secimi tersine cevir",
            shortcut: "Ctrl+I",
            action: UiAction::InvertSelection(active_pane),
        },
    ]
}

/// Renders the fuzzy-searchable Command Palette (`Ctrl+P`) with 40+ actions.
pub fn render_command_palette(
    ctx: &egui::Context,
    tools: &mut PowerToolState,
    snap: &UiContextSnapshot<'_>,
) -> Option<UiAction> {
    let palette = snap.palette;
    let lang = snap.lang;
    let commands = build_commands(lang, snap.active_pane);

    // Filter & rank using nucleo-matcher
    let query = tools.palette_query.trim().to_string();
    let mut ranked: Vec<(usize, u32)> = if query.is_empty() {
        (0..commands.len()).map(|i| (i, 0)).collect()
    } else {
        let pattern = Pattern::parse(&query, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();
        PALETTE_MATCHER.with(|cell| {
            let mut matcher = cell.borrow_mut();
            let mut out = Vec::new();
            for (idx, cmd) in commands.iter().enumerate() {
                let haystack = format!("{} {} {}", cmd.category, cmd.label, cmd.keywords);
                let score = pattern.score(Utf32Str::new(&haystack, &mut buf), &mut matcher);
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
        return Some(UiAction::CloseTool);
    }

    let palette_width = (screen.width() * 0.60).clamp(440.0, 620.0);
    let top_y = (screen.height() * 0.12).max(54.0);

    egui::Area::new(Id::new("velofm_command_palette"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, top_y))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.bg_elevated)
                .stroke(Stroke::new(1.5_f32, palette.accent))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(palette_width);

                    // Search input
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(">")
                                .strong()
                                .monospace()
                                .color(palette.accent),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut tools.palette_query)
                                .id(Id::new("velofm_palette_input"))
                                .desired_width(palette_width - 36.0)
                                .hint_text(tr(lang, "palette.placeholder")),
                        );
                        resp.request_focus();
                        if resp.changed() {
                            tools.palette_selected = 0;
                        }
                    });

                    ui.add_space(6.0);
                    ui.separator();

                    if ranked.is_empty() {
                        ui.add_space(12.0);
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "palette.empty"))
                                    .color(palette.text_muted),
                            );
                        });
                        ui.add_space(12.0);
                    } else {
                        let list_max_h = (screen.height() * 0.46).clamp(240.0, 326.0);
                        ScrollArea::vertical()
                            .max_height(list_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (row_idx, (cmd_idx, _score)) in ranked.drain(..).enumerate() {
                                    let cmd = &commands[cmd_idx];
                                    let is_selected = row_idx == tools.palette_selected;
                                    let row_bg = if is_selected {
                                        palette.bg_selected
                                    } else {
                                        Color32::TRANSPARENT
                                    };

                                    let resp = egui::Frame::new()
                                        .fill(row_bg)
                                        .corner_radius(CornerRadius::same(5))
                                        .inner_margin(Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.set_width(palette_width - 22.0);
                                            ui.horizontal(|ui| {
                                                // Category pill
                                                egui::Frame::new()
                                                    .fill(palette.bg_secondary)
                                                    .corner_radius(CornerRadius::same(4))
                                                    .inner_margin(Margin::symmetric(5, 1))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(cmd.category)
                                                                .small()
                                                                .color(palette.accent),
                                                        );
                                                    });

                                                ui.label(
                                                    RichText::new(&cmd.label).color(
                                                        if is_selected {
                                                            palette.text_primary
                                                        } else {
                                                            palette.text_secondary
                                                        },
                                                    ),
                                                );

                                                if !cmd.shortcut.is_empty() {
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            egui::Frame::new()
                                                                .fill(palette.bg_primary)
                                                                .stroke(Stroke::new(
                                                                    1.0_f32,
                                                                    palette.border,
                                                                ))
                                                                .corner_radius(CornerRadius::same(4))
                                                                .inner_margin(Margin::symmetric(
                                                                    6, 1,
                                                                ))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        RichText::new(cmd.shortcut)
                                                                            .small()
                                                                            .monospace()
                                                                            .color(
                                                                                palette.text_muted,
                                                                            ),
                                                                    );
                                                                });
                                                        },
                                                    );
                                                }
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());

                                    if is_selected && (up_pressed || down_pressed) {
                                        resp.scroll_to_me(Some(egui::Align::Center));
                                    }
                                    if resp.hovered() {
                                        tools.palette_selected = row_idx;
                                    }
                                    if resp.clicked() {
                                        chosen_action = Some(cmd.action.clone());
                                    }
                                }
                            });
                        ui.add_space(4.0);
                    }
                });
        });

    if let Some(action) = chosen_action {
        tools.palette_query.clear();
        tools.palette_selected = 0;
        if !matches!(action, UiAction::OpenTool(_)) {
            tools.active_tool = None;
        }
        return Some(action);
    }

    None
}
