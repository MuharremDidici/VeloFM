use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use velofm::fs_core::operations::{execute_transfer, redo_action, undo_action};
use velofm::fs_core::scanner::scan_directory;
use velofm::model::{
    tr, AppConfig, BatchRenameRule, ClickMode, ConflictAction, ConflictPolicy, DateFormat,
    DragDropPolicy, EntryKind, FileAttributes, FileEntry, Language, SettingsSection, StartupMode,
    TerminalApp, ThemeKind, TransferJob, TransferKind, TransferState, UiDensity, UndoAction,
    ViewMode,
};
use velofm::tools::batch_rename::preview_batch_rename_fast;
use velofm::tools::duplicates::find_duplicates;
use velofm::tools::search::fuzzy_filter_entries;

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "velofm_bench_{label}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn bench_scan_10k() {
    let dir = make_temp_dir("scan10k");
    for i in 0..10_000 {
        let p = dir.join(format!("item_{i:05}.txt"));
        fs::File::create(p).expect("create synthetic file");
    }

    // Warm filesystem metadata cache slightly, then measure scan_directory
    let cancel = AtomicBool::new(false);
    let _ = scan_directory(&dir, true, &cancel).expect("warmup scan");

    let start = Instant::now();
    let entries = scan_directory(&dir, true, &cancel).expect("scan 10k");
    let elapsed = start.elapsed();
    assert_eq!(entries.len(), 10_000);
    eprintln!("bench_scan_10k: {:.2} ms", elapsed.as_secs_f64() * 1000.0);

    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_millis() < 25,
        "bench_scan_10k took {} ms (budget < 25 ms)",
        elapsed.as_millis()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bench_fuzzy_filter_50k() {
    let entries: Vec<FileEntry> = (0..50_000)
        .map(|i| FileEntry {
            name: format!("project_module_{i:05}_handler.rs"),
            path: PathBuf::from(format!("C:\\work\\project_module_{i:05}_handler.rs")),
            kind: EntryKind::File,
            size: 1024,
            modified: None,
            created: None,
            extension: "rs".to_string(),
            attributes: FileAttributes::ARCHIVE,
            git_status: None,
            tag: None,
        })
        .collect();

    let start = Instant::now();
    let hits = fuzzy_filter_entries(&entries, "mod_42_hand");
    let elapsed = start.elapsed();
    assert!(!hits.is_empty());
    eprintln!(
        "bench_fuzzy_filter_50k: {:.2} ms ({} hits)",
        elapsed.as_secs_f64() * 1000.0,
        hits.len()
    );

    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_millis() < 15,
        "bench_fuzzy_filter_50k took {} ms (budget < 15 ms)",
        elapsed.as_millis()
    );
}

#[test]
fn bench_duplicates_1k() {
    let dir = make_temp_dir("dup1k");
    for i in 0..1_000usize {
        let p = dir.join(format!("dup_{i:04}.bin"));
        // 500 unique groups of 2 identical 4 KiB files each
        let group_id = (i % 500) as u8;
        let mut payload = vec![group_id; 4096];
        payload[0] = ((i % 500) >> 8) as u8;
        fs::write(p, payload).expect("write dup file");
    }

    let cancel = AtomicBool::new(false);
    let start = Instant::now();
    let groups = find_duplicates(std::slice::from_ref(&dir), 1024, &cancel, |_, _, _| {})
        .expect("find duplicates");
    let elapsed = start.elapsed();
    assert_eq!(groups.len(), 500);
    eprintln!(
        "bench_duplicates_1k: {:.2} ms ({} groups)",
        elapsed.as_secs_f64() * 1000.0,
        groups.len()
    );

    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_millis() < 50,
        "bench_duplicates_1k took {} ms (budget < 50 ms)",
        elapsed.as_millis()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn i18n_keys_parity_check() {
    let keys = [
        "app.title",
        "nav.back",
        "nav.forward",
        "nav.up",
        "nav.refresh",
        "nav.home",
        "nav.address_placeholder",
        "nav.filter_placeholder",
        "action.new_folder",
        "action.new_file",
        "action.copy",
        "action.cut",
        "action.paste",
        "action.rename",
        "action.delete",
        "action.delete_perm",
        "action.properties",
        "action.open",
        "action.open_with",
        "action.open_admin",
        "action.open_terminal",
        "action.copy_path",
        "action.undo",
        "action.redo",
        "action.select_all",
        "action.dual_pane",
        "action.preview",
        "action.quick_look",
        "action.command_palette",
        "action.hidden_files",
        "action.extensions",
        "action.settings",
        "action.shortcuts",
        "action.pin",
        "action.unpin",
        "action.copy_to_other",
        "action.move_to_other",
        "tool.treemap",
        "tool.batch_rename",
        "tool.search",
        "tool.duplicates",
        "tool.archive",
        "tool.dir_diff",
        "tool.hashes",
        "tool.compress_zip",
        "tool.extract_zip",
        "sidebar.quick_access",
        "sidebar.pinned",
        "sidebar.drives",
        "sidebar.tags",
        "sidebar.workspaces",
        "sidebar.save_workspace",
        "sidebar.empty_pinned",
        "sidebar.empty_workspaces",
        "folder.desktop",
        "folder.downloads",
        "folder.documents",
        "folder.pictures",
        "folder.music",
        "folder.videos",
        "folder.home",
        "col.name",
        "col.size",
        "col.modified",
        "col.type",
        "col.ext",
        "col.git",
        "view.details",
        "view.grid",
        "view.compact",
        "kind.folder",
        "kind.file",
        "kind.symlink",
        "theme.label",
        "theme.dark",
        "theme.light",
        "theme.mocha",
        "theme.nord",
        "theme.hc",
        "density.label",
        "density.compact",
        "density.default",
        "density.comfortable",
        "lang.label",
        "tag.red",
        "tag.orange",
        "tag.yellow",
        "tag.green",
        "tag.blue",
        "tag.purple",
        "tag.gray",
        "tag.clear",
        "preview.title",
        "preview.empty",
        "preview.loading",
        "preview.binary",
        "preview.archive",
        "preview.dir",
        "preview.lines",
        "palette.placeholder",
        "palette.empty",
        "palette.cat.navigation",
        "palette.cat.file",
        "palette.cat.view",
        "palette.cat.tools",
        "palette.cat.theme",
        "palette.cat.workspace",
        "search.title",
        "search.name_pattern",
        "search.content_pattern",
        "search.root",
        "search.respect_gitignore",
        "search.regex",
        "search.start",
        "search.stop",
        "search.hits",
        "treemap.title",
        "treemap.scan",
        "treemap.scanning",
        "treemap.up",
        "rename.title",
        "rename.find",
        "rename.replace",
        "rename.template",
        "rename.case",
        "rename.regex",
        "rename.original",
        "rename.new_name",
        "rename.status",
        "rename.apply",
        "rename.collision",
        "rename.invalid",
        "rename.ok",
        "dup.title",
        "dup.scan",
        "dup.min_size",
        "dup.keep_oldest",
        "dup.keep_newest",
        "dup.trash_selected",
        "dup.wasted",
        "archive.title",
        "archive.extract_to",
        "archive.extract_all",
        "archive.create",
        "archive.entries",
        "diff.title",
        "diff.compare",
        "diff.recursive",
        "diff.verify_hash",
        "diff.sync_lr",
        "diff.sync_rl",
        "diff.same",
        "diff.left_only",
        "diff.right_only",
        "diff.newer_left",
        "diff.newer_right",
        "diff.different",
        "transfer.queue",
        "transfer.idle",
        "transfer.pause",
        "transfer.resume",
        "transfer.cancel",
        "conflict.title",
        "conflict.message",
        "conflict.overwrite",
        "conflict.skip",
        "conflict.rename_auto",
        "conflict.apply_all",
        "modal.confirm",
        "modal.cancel",
        "modal.close",
        "modal.save",
        "modal.create",
        "modal.delete_title",
        "modal.delete_trash_msg",
        "modal.delete_perm_msg",
        "modal.new_folder_prompt",
        "modal.new_file_prompt",
        "modal.rename_prompt",
        "modal.workspace_prompt",
        "props.location",
        "props.size",
        "props.created",
        "props.modified",
        "props.attributes",
        "props.compute_hashes",
        "settings.title",
        "settings.folders_first",
        "settings.show_hidden",
        "settings.show_extensions",
        "settings.confirm_delete",
        "terminal.title",
        "terminal.placeholder",
        "terminal.clear",
        "terminal.run",
        "status.items",
        "status.selected",
        "status.free",
        "status.empty_dir",
        "status.cut",
        "status.copied",
        "tool.quick_jump",
        "tool.shelf",
        "tool.folder_sizes",
        "action.invert_selection",
        "action.open_new_tab",
        "action.copy_name",
        "action.add_to_shelf",
        "shelf.copy_here",
        "shelf.move_here",
        "shelf.zip_here",
        "shelf.clear",
        "shelf.empty",
        "drop.overlay",
        "err.access_denied",
        "err.not_found",
        "err.zip_slip",
        "tab.duplicate",
        "tab.close_others",
        "tab.close_right",
        "tab.reopen",
        "breadcrumb.siblings",
        "props.multi_title",
        "props.verify_hash",
        "undo.history",
        "settings.sec.general",
        "settings.sec.appearance",
        "settings.sec.browsing",
        "settings.sec.file_ops",
        "settings.sec.performance",
        "settings.sec.preview_terminal",
        "settings.sec.shortcuts",
        "settings.sec.system",
        "settings.sec.about",
        "toast.copied_items",
        "toast.cut_items",
        "toast.config_reset",
        "toast.cache_cleared",
    ];
    for key in keys {
        let e = tr(Language::En, key);
        let t = tr(Language::Tr, key);
        assert!(!e.is_empty() && e != key, "Missing EN key: {key}");
        assert!(!t.is_empty() && t != key, "Missing TR key: {key}");
    }
}

#[test]
fn app_config_defaults_backcompat_and_roundtrip() {
    let def = AppConfig::default();
    assert_eq!(def.theme, ThemeKind::ObsidianDark);
    assert_eq!(def.density, UiDensity::Default);
    assert_eq!(def.startup_mode, StartupMode::LastSession);
    assert!(def.restore_tabs_on_startup);
    assert!(def.remember_window_size);
    assert_eq!(def.undo_history_limit, 50);

    // Partial legacy TOML deserializes cleanly with defaults for new fields
    let legacy = r#"
theme = "FluentLight"
language = "Tr"
dual_pane = true
show_hidden = true
default_view_mode = "CompactList"
"#;
    let mut parsed: AppConfig = toml::from_str::<AppConfig>(legacy)
        .expect("legacy config parse")
        .sanitized();
    assert_eq!(parsed.theme, ThemeKind::FluentLight);
    assert_eq!(parsed.language, Language::Tr);
    assert_eq!(parsed.default_view_mode, ViewMode::CompactList);
    assert_eq!(parsed.click_mode, ClickMode::DoubleClick);
    assert_eq!(parsed.drag_drop_policy, DragDropPolicy::AutoVolume);

    // Mutate new fields, serialize, and roundtrip
    parsed.custom_accent = Some([0x39, 0xC5, 0xCF]);
    parsed.font_scale = 1.2;
    parsed.click_mode = ClickMode::SingleClick;
    parsed.date_format = DateFormat::Relative;
    parsed.default_conflict_policy = ConflictPolicy::OverwriteIfNewer;
    parsed.external_terminal = TerminalApp::PowerShell7;

    let raw = toml::to_string_pretty(&parsed).expect("serialize");
    let roundtrip: AppConfig = toml::from_str::<AppConfig>(&raw)
        .expect("roundtrip")
        .sanitized();
    assert_eq!(roundtrip.custom_accent, Some([0x39, 0xC5, 0xCF]));
    assert!((roundtrip.font_scale - 1.2).abs() < 0.001);
    assert_eq!(roundtrip.click_mode, ClickMode::SingleClick);
    assert_eq!(roundtrip.date_format, DateFormat::Relative);
    assert_eq!(
        roundtrip.default_conflict_policy,
        ConflictPolicy::OverwriteIfNewer
    );
    assert_eq!(roundtrip.external_terminal, TerminalApp::PowerShell7);

    // Section reset preserves other sections
    let mut reset_test = roundtrip.clone();
    reset_test.reset_section(SettingsSection::Appearance);
    assert_eq!(reset_test.theme, ThemeKind::ObsidianDark);
    assert_eq!(reset_test.custom_accent, None);
    assert_eq!(reset_test.click_mode, ClickMode::SingleClick);
}

#[test]
fn undo_action_copy_supports_undo_and_redo() {
    let root = make_temp_dir("undo_copy");
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let src_file = src_dir.join("notes.txt");
    let dst_file = dst_dir.join("notes.txt");
    fs::write(&src_file, b"hello velofm copy undo/redo").unwrap();

    let mut job = TransferJob {
        id: 1,
        kind: TransferKind::Copy,
        sources: vec![src_file.clone()],
        destination: dst_dir.clone(),
        state: TransferState::Queued,
        bytes_done: 0,
        bytes_total: 0,
        items_done: 0,
        items_total: 0,
        current_item: String::new(),
        bytes_per_sec: 0.0,
        eta_seconds: None,
    };
    let cancel = AtomicBool::new(false);
    let paused = AtomicBool::new(false);
    let (tx, _rx) = crossbeam_channel::unbounded();
    let ctx = egui::Context::default();

    let undo = execute_transfer(&mut job, &cancel, &paused, &tx, &ctx, |_, _| {
        ConflictAction::Overwrite
    })
    .expect("transfer ok")
    .expect("undo action");
    assert!(matches!(undo, UndoAction::Copy { .. }));
    assert!(dst_file.exists());

    let redo = undo_action(&undo).expect("undo copy").expect("redo");
    assert!(!dst_file.exists());

    let _ = redo_action(&redo).expect("redo copy");
    assert!(dst_file.exists());
    assert_eq!(fs::read(&dst_file).unwrap(), b"hello velofm copy undo/redo");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn bench_batch_rename_preview_fast_2k() {
    let entries: Vec<FileEntry> = (0..2_000)
        .map(|i| FileEntry {
            name: format!("IMG_{i:04}_raw.png"),
            path: PathBuf::from(format!("C:\\photos\\IMG_{i:04}_raw.png")),
            kind: EntryKind::File,
            size: 2048,
            modified: None,
            created: None,
            extension: "png".to_string(),
            attributes: FileAttributes::ARCHIVE,
            git_status: None,
            tag: None,
        })
        .collect();
    let rule = BatchRenameRule {
        find: "raw".to_string(),
        replace: "edited".to_string(),
        template: "{name}_{n}".to_string(),
        counter_start: 1,
        counter_step: 1,
        ..Default::default()
    };

    let start = Instant::now();
    let previews = preview_batch_rename_fast(&entries, std::slice::from_ref(&rule));
    let elapsed = start.elapsed();
    assert_eq!(previews.len(), 2_000);
    assert!(previews.iter().all(|p| p.changed && !p.is_invalid));
    eprintln!(
        "bench_batch_rename_preview_fast_2k: {:.2} ms",
        elapsed.as_secs_f64() * 1000.0
    );

    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_millis() < 15,
        "bench_batch_rename_preview_fast_2k took {} ms (budget < 15 ms)",
        elapsed.as_millis()
    );
}
