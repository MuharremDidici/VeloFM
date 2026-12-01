use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use velofm::fs_core::scanner::scan_directory;
use velofm::model::{EntryKind, FileAttributes, FileEntry, Language, tr};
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
    ];
    for key in keys {
        let e = tr(Language::En, key);
        let t = tr(Language::Tr, key);
        assert!(!e.is_empty() && e != key, "Missing EN key: {key}");
        assert!(!t.is_empty() && t != key, "Missing TR key: {key}");
    }
}
