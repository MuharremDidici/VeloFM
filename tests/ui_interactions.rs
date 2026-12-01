use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
use std::collections::HashMap;
use std::path::PathBuf;
use velofm::model::{EntryKind, FileAttributes, FileEntry, Language, ThemeKind, UiDensity, ViewMode};
use velofm::ui::pane::render_pane;
use velofm::ui::theme::ThemePalette;
use velofm::ui::toolbar::render_toolbar;
use velofm::ui::{PaneState, UiAction, UiContextSnapshot};

fn make_test_pane(view_mode: ViewMode) -> PaneState {
    let root = PathBuf::from("C:\\Users\\Gaming\\Downloads");
    let mut pane = PaneState::new(0, root.clone(), view_mode);
    let entries = vec![
        FileEntry {
            name: "AlphaFolder".to_string(),
            path: root.join("AlphaFolder"),
            kind: EntryKind::Directory,
            size: 0,
            modified: None,
            created: None,
            extension: String::new(),
            attributes: FileAttributes::DIRECTORY,
            git_status: None,
            tag: None,
        },
        FileEntry {
            name: "BetaFile.txt".to_string(),
            path: root.join("BetaFile.txt"),
            kind: EntryKind::File,
            size: 1234,
            modified: None,
            created: None,
            extension: "txt".to_string(),
            attributes: FileAttributes::ARCHIVE,
            git_status: None,
            tag: None,
        },
    ];
    let tab = pane.current_tab_mut();
    tab.entries = entries;
    tab.filtered_indices = vec![0, 1];
    pane
}

fn run_pane_frame(
    ctx: &egui::Context,
    pane: &mut PaneState,
    palette: &ThemePalette,
    events: Vec<Event>,
    time: f64,
) -> Vec<UiAction> {
    let mut emitted = Vec::new();
    let tags = HashMap::new();
    let snap = UiContextSnapshot {
        lang: Language::Tr,
        theme: ThemeKind::ObsidianDark,
        density: UiDensity::Default,
        palette,
        dual_pane: false,
        show_preview: false,
        show_hidden: false,
        show_extensions: true,
        active_pane: 0,
        transfers: &[],
        preview: None,
        tags: &tags,
    };
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        time: Some(time),
        events,
        ..Default::default()
    };
    let _ = ctx.run(raw, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            emitted = render_pane(ui, pane, true, &snap);
        });
    });
    emitted
}

fn find_clickable_entry_pos(
    ctx: &egui::Context,
    pane: &mut PaneState,
    palette: &ThemePalette,
    target_path: &PathBuf,
) -> Pos2 {
    // Warmup layout pass
    let mut t = 0.1;
    run_pane_frame(ctx, pane, palette, vec![], t);
    t += 0.1;

    // Probe a vertical strip where the first item renders in Details / Grid / CompactList
    for y_step in (55..=145).step_by(10) {
        let pos = Pos2::new(90.0, y_step as f32);
        let events = vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ];
        let actions = run_pane_frame(ctx, pane, palette, events, t);
        t += 0.5;
        if actions
            .iter()
            .any(|a| matches!(a, UiAction::SelectEntry { path, .. } if path == target_path))
        {
            return pos;
        }
    }
    panic!(
        "Could not click target entry {:?} in view mode {:?}",
        target_path,
        pane.current_tab().view_mode
    );
}

#[test]
fn folder_click_and_double_click_work_in_all_view_modes() {
    let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);

    for mode in [ViewMode::Details, ViewMode::Grid, ViewMode::CompactList] {
        let ctx = egui::Context::default();
        let mut pane = make_test_pane(mode);
        let target = pane.current_tab().entries[0].path.clone();

        // 1. Verify single click selects the folder
        let pos = find_clickable_entry_pos(&ctx, &mut pane, &palette, &target);

        // 2. Verify double-click opens the folder (well after probe click so egui sees count == 2, not triple-click)
        let mut actions = Vec::new();
        for (dt, pressed) in [(5.00, true), (5.02, false), (5.08, true), (5.10, false)] {
            let events = vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ];
            actions.extend(run_pane_frame(&ctx, &mut pane, &palette, events, dt));
        }

        assert!(
            actions
                .iter()
                .any(|a| matches!(a, UiAction::OpenEntry { path, .. } if path == &target)),
            "Expected UiAction::OpenEntry on double-click in {mode:?}, got {actions:?}"
        );
    }
}

#[test]
fn tab_close_button_and_breadcrumb_click_are_not_occluded() {
    let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);
    let ctx = egui::Context::default();
    let mut pane = make_test_pane(ViewMode::Details);
    let tags = HashMap::new();
    let snap = UiContextSnapshot {
        lang: Language::Tr,
        theme: ThemeKind::ObsidianDark,
        density: UiDensity::Default,
        palette: &palette,
        dual_pane: false,
        show_preview: false,
        show_hidden: false,
        show_extensions: true,
        active_pane: 0,
        transfers: &[],
        preview: None,
        tags: &tags,
    };

    // Layout pass for toolbar
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        time: Some(0.1),
        ..Default::default()
    };
    let _ = ctx.run(raw, |ctx| {
        egui::TopBottomPanel::top("tb").show(ctx, |ui| {
            let _ = render_toolbar(ui, &mut pane, &snap);
        });
    });

    // Click first breadcrumb segment ("C:\") around x=145..220, y=18
    let mut navigated = false;
    for x in (130..=230).step_by(10) {
        let pos = Pos2::new(x as f32, 18.0);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            time: Some(0.2 + (x as f64) * 0.01),
            events: vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut actions = Vec::new();
        let _ = ctx.run(raw, |ctx| {
            egui::TopBottomPanel::top("tb").show(ctx, |ui| {
                actions = render_toolbar(ui, &mut pane, &snap);
            });
        });
        if actions.iter().any(|a| matches!(a, UiAction::Navigate { .. })) {
            navigated = true;
            break;
        }
    }
    assert!(navigated, "Breadcrumb segment click should emit UiAction::Navigate");
}

#[test]
fn confirm_delete_modal_accepts_enter_key() {
    use velofm::model::AppConfig;
    use velofm::ui::modals::render_modals;
    use velofm::ui::ActiveModal;

    let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);
    let ctx = egui::Context::default();
    let cfg = AppConfig::default();
    let tags = HashMap::new();
    let snap = UiContextSnapshot {
        lang: Language::Tr,
        theme: ThemeKind::ObsidianDark,
        density: UiDensity::Default,
        palette: &palette,
        dual_pane: false,
        show_preview: false,
        show_hidden: false,
        show_extensions: true,
        active_pane: 0,
        transfers: &[],
        preview: None,
        tags: &tags,
    };
    let target = PathBuf::from("C:\\Users\\Gaming\\test_perm.txt");
    let mut modal = Some(ActiveModal::ConfirmDelete {
        paths: vec![target.clone()],
        permanent: true,
    });

    // Warmup frame
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            time: Some(0.1),
            ..Default::default()
        },
        |ctx| {
            let _ = render_modals(ctx, &mut modal, &cfg, &snap);
        },
    );

    // Press Enter to confirm permanent delete
    let mut actions = Vec::new();
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            time: Some(0.2),
            events: vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| {
            actions = render_modals(ctx, &mut modal, &cfg, &snap);
        },
    );

    assert!(
        actions.iter().any(|a| matches!(
            a,
            UiAction::ConfirmDelete { permanent: true, paths } if paths == &vec![target.clone()]
        )),
        "Expected ConfirmDelete {{ permanent: true }} on Enter, got {actions:?}"
    );
}

#[test]
fn terminal_drawer_never_overflows_at_min_or_narrow_sizes() {
    use velofm::ui::terminal_drawer::render_terminal_drawer;
    use velofm::ui::TerminalDrawerState;

    let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);
    let long_cwd = PathBuf::from(
        r"C:\Users\Gaming\Documents\GitHub\very-long-project-folder-name\sub\nested",
    );
    let tags = HashMap::new();
    let snap = UiContextSnapshot {
        lang: Language::Tr,
        theme: ThemeKind::ObsidianDark,
        density: UiDensity::Default,
        palette: &palette,
        dual_pane: false,
        show_preview: false,
        show_hidden: false,
        show_extensions: true,
        active_pane: 0,
        transfers: &[],
        preview: None,
        tags: &tags,
    };

    for (vw, vh, min_h, def_h) in [(860.0_f32, 600.0_f32, 200.0_f32, 200.0_f32), (1400.0, 800.0, 200.0, 280.0)] {
        let ctx = egui::Context::default();
        let mut state = TerminalDrawerState {
            open: true,
            height: def_h,
            log: (1..=20)
                .map(|i| (format!("echo line-{i}"), format!("output line {i}"), false))
                .collect(),
            ..Default::default()
        };

        let run_frame = |events: Vec<Event>, t: f64, st: &mut TerminalDrawerState| -> (Vec<UiAction>, Rect) {
            let mut acts = Vec::new();
            let mut rect = Rect::NOTHING;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(vw, vh))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                let frame = egui::Frame::side_top_panel(&ctx.style())
                    .fill(palette.bg_secondary)
                    .inner_margin(egui::Margin::symmetric(10, 8));
                let resp = egui::TopBottomPanel::bottom("velofm_terminal_drawer_test")
                    .frame(frame)
                    .resizable(true)
                    .default_height(def_h)
                    .min_height(min_h)
                    .max_height((vh * 0.65).max(320.0))
                    .show(ctx, |ui| {
                        acts = render_terminal_drawer(ui, &long_cwd, st, &snap);
                    });
                rect = resp.response.rect;
            });
            (acts, rect)
        };

        // Warmup layout
        let (_, panel_rect) = run_frame(vec![], 0.1, &mut state);
        assert!(
            panel_rect.height() >= min_h - 1.0 && panel_rect.height() <= (vh * 0.65).max(320.0),
            "Panel height {} out of bounds for viewport {vw}x{vh}",
            panel_rect.height()
        );
        assert!(
            panel_rect.max.x <= vw + 1.0 && panel_rect.max.y <= vh + 1.0,
            "Panel rect {:?} overflowed viewport {vw}x{vh}",
            panel_rect
        );

        // Click inside bottom input bar (must be inside panel_rect and focus TextEdit)
        let input_click = Pos2::new(panel_rect.center().x, panel_rect.max.y - 24.0);
        let click_events = vec![
            Event::PointerMoved(input_click),
            Event::PointerButton {
                pos: input_click,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: input_click,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ];
        let _ = run_frame(click_events, 0.2, &mut state);

        // Type "dir" and click the pinned right Run button
        state.input = "dir".to_string();
        let run_btn_pos = Pos2::new(panel_rect.max.x - 42.0, panel_rect.max.y - 24.0);
        let run_events = vec![
            Event::PointerMoved(run_btn_pos),
            Event::PointerButton {
                pos: run_btn_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: run_btn_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ];
        let (acts, _) = run_frame(run_events, 0.3, &mut state);
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::RunTerminalCommand(c) if c == "dir")),
            "Expected Run button inside panel bounds {panel_rect:?} to trigger dir at {vw}x{vh}, got {acts:?}"
        );
    }
}

#[test]
fn terminal_drawer_submits_on_enter_and_supports_history() {
    use velofm::ui::terminal_drawer::render_terminal_drawer;
    use velofm::ui::TerminalDrawerState;

    let palette = ThemePalette::from_theme(ThemeKind::ObsidianDark);
    let ctx = egui::Context::default();
    let cwd = PathBuf::from(r"C:\Users\Gaming\Downloads");
    let tags = HashMap::new();
    let snap = UiContextSnapshot {
        lang: Language::Tr,
        theme: ThemeKind::ObsidianDark,
        density: UiDensity::Default,
        palette: &palette,
        dual_pane: false,
        show_preview: false,
        show_hidden: false,
        show_extensions: true,
        active_pane: 0,
        transfers: &[],
        preview: None,
        tags: &tags,
    };

    let mut state = TerminalDrawerState {
        open: true,
        focus_input: true,
        ..Default::default()
    };

    let run = |events: Vec<Event>, t: f64, st: &mut TerminalDrawerState| -> Vec<UiAction> {
        let mut acts = Vec::new();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            egui::TopBottomPanel::bottom("velofm_terminal_drawer_enter_test")
                .default_height(280.0)
                .show(ctx, |ui| {
                    acts = render_terminal_drawer(ui, &cwd, st, &snap);
                });
        });
        acts
    };

    // Frame 1: consumes focus_input and focuses velofm_terminal_input
    let _ = run(vec![], 0.1, &mut state);
    assert!(!state.focus_input, "focus_input flag should be consumed");

    // Frame 2: enter text and press Enter
    let acts = run(
        vec![
            Event::Text("git status".to_string()),
            Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ],
        0.2,
        &mut state,
    );
    assert!(
        acts.iter().any(|a| matches!(a, UiAction::RunTerminalCommand(c) if c == "git status")),
        "Expected Enter key to submit 'git status', got {acts:?}"
    );
    assert!(state.input.is_empty(), "Input should clear after submit");

    // Simulate app.rs recording history and test ArrowUp recall
    state.history.push("git status".to_string());
    let _ = run(
        vec![Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.3,
        &mut state,
    );
    assert_eq!(state.input, "git status");
}
