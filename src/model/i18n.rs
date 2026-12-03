use crate::model::config::Language;

/// Looks up a localized UI string for `lang` and `key`.
/// Falls back to `key` itself if an unknown key is requested so UI never panics.
pub fn tr(lang: Language, key: &'static str) -> &'static str {
    match lang {
        Language::En => en(key),
        Language::Tr => tr_str(key),
    }
}

/// Looks up a localized template string and replaces `{name}` placeholders using `args`.
pub fn tr_fmt(lang: Language, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut out = tr(lang, key).to_string();
    for (k, v) in args {
        let needle = format!("{{{k}}}");
        if out.contains(&needle) {
            out = out.replace(&needle, v);
        }
    }
    out
}

fn en(key: &'static str) -> &'static str {
    match key {
        // App & Navigation
        "app.title" => "VeloFM",
        "nav.back" => "Back",
        "nav.forward" => "Forward",
        "nav.up" => "Up",
        "nav.refresh" => "Refresh",
        "nav.home" => "Home",
        "nav.address_placeholder" => "Enter path...",
        "nav.filter_placeholder" => "Filter (Ctrl+F)...",

        // Toolbar & Context Actions
        "action.new_folder" => "New Folder",
        "action.new_file" => "New File",
        "action.copy" => "Copy",
        "action.cut" => "Cut",
        "action.paste" => "Paste",
        "action.paste_into_folder" => "Paste into Folder",
        "action.rename" => "Rename",
        "action.delete" => "Delete",
        "action.delete_perm" => "Delete Permanently",
        "action.properties" => "Properties",
        "action.open" => "Open",
        "action.open_with" => "Open With...",
        "action.open_selected_with" => "Open Selected With...",
        "action.open_admin" => "Run as Administrator",
        "action.open_terminal" => "PowerShell Drawer",
        "action.open_editor" => "Open in External Editor",
        "action.reveal_explorer" => "Reveal in Windows Explorer",
        "action.copy_path" => "Copy Path",
        "action.undo" => "Undo",
        "action.redo" => "Redo",
        "action.select_all" => "Select All",
        "action.select_none" => "Clear Selection",
        "action.clear_selection" => "Clear Selection",
        "action.clear_filter" => "Clear Inline Filter",
        "action.dual_pane" => "Dual Pane",
        "action.preview" => "Preview",
        "action.quick_look" => "Quick Look",
        "action.command_palette" => "Command Palette",
        "action.hidden_files" => "Hidden Files",
        "action.extensions" => "Extensions",
        "action.settings" => "Settings",
        "action.shortcuts" => "Shortcuts",
        "action.pin" => "Pin to Quick Access",
        "action.unpin" => "Unpin",
        "action.copy_to_other" => "Copy to Other Pane",
        "action.move_to_other" => "Move to Other Pane",
        "action.duplicate_items" => "Duplicate",
        "action.batch_rename" => "Batch Rename...",
        "action.compute_folder_size" => "Calculate Folder Size",
        "action.invert_selection" => "Invert Selection",
        "action.open_new_tab" => "Open in New Tab",
        "action.open_other_pane" => "Open in Other Pane",
        "action.copy_name" => "Copy Name(s)",
        "action.add_to_shelf" => "Add to File Shelf",
        "context.open_with_velofm" => "Open with VeloFM",

        // Tabs & Breadcrumbs
        "tab.new" => "New Tab",
        "tab.duplicate" => "Duplicate Tab",
        "tab.close" => "Close Tab",
        "tab.close_others" => "Close Other Tabs",
        "tab.close_right" => "Close Tabs to Right",
        "tab.reopen" => "Reopen Closed Tab",
        "tab.copy_path" => "Copy Tab Path",
        "tab.open_other_pane" => "Open in Other Pane",
        "tab.next" => "Next Tab",
        "tab.prev" => "Previous Tab",
        "breadcrumb.copy_path" => "Copy Folder Path",
        "breadcrumb.open_new_tab" => "Open in New Tab",
        "breadcrumb.open_other_pane" => "Open in Other Pane",
        "breadcrumb.open_terminal" => "Open in External Terminal",
        "breadcrumb.edit_path" => "Edit Address (Ctrl+L)",
        "breadcrumb.siblings" => "Sibling Folders",

        // Tools
        "tool.treemap" => "Disk Usage Treemap",
        "tool.batch_rename" => "Batch Rename Studio",
        "tool.search" => "Deep Search & Grep",
        "tool.duplicates" => "Duplicate Finder",
        "tool.archive" => "ZIP Archive Manager",
        "tool.dir_diff" => "Directory Diff & Sync",
        "tool.hashes" => "Checksums (CRC32/SHA256/BLAKE3)",
        "tool.compress_zip" => "Compress to ZIP...",
        "tool.extract_zip" => "Extract ZIP Here",
        "tool.quick_jump" => "Quick Folder Jump",
        "tool.shelf" => "Staging File Shelf",
        "tool.folder_sizes" => "Calculate Folder Sizes",

        // Sidebar
        "sidebar.quick_access" => "QUICK ACCESS",
        "sidebar.pinned" => "PINNED",
        "sidebar.drives" => "DRIVES",
        "sidebar.tree" => "FOLDER TREE",
        "sidebar.tags" => "COLOR TAGS",
        "sidebar.workspaces" => "WORKSPACES",
        "sidebar.save_workspace" => "Save Workspace",
        "sidebar.delete_workspace" => "Delete Workspace",
        "sidebar.empty_pinned" => "No pinned folders",
        "sidebar.empty_workspaces" => "No saved workspaces",
        "sidebar.drive_fallback" => "Drive",
        "sidebar.local_disk" => "Local Disk",
        "sidebar.free_of" => "{free} free / {total}",
        "sidebar.recycle_bin" => "Recycle Bin",
        "sidebar.empty_recycle_bin" => "Empty Recycle Bin",
        "sidebar.restore_recycle" => "Restore Selected",
        "sidebar.collapse" => "Collapse Sidebar",
        "sidebar.expand" => "Expand Sidebar",

        // Known Folders
        "folder.desktop" => "Desktop",
        "folder.downloads" => "Downloads",
        "folder.documents" => "Documents",
        "folder.pictures" => "Pictures",
        "folder.music" => "Music",
        "folder.videos" => "Videos",
        "folder.home" => "Home",

        // Columns & Views
        "col.name" => "Name",
        "col.size" => "Size",
        "col.modified" => "Date Modified",
        "col.type" => "Type",
        "col.ext" => "Ext",
        "col.git" => "Git",
        "col.tag" => "Tag",
        "view.details" => "Details",
        "view.grid" => "Grid",
        "view.compact" => "Compact",
        "view.empty_hint" => "Drop files here or press Ctrl+Shift+N to create a folder",
        "view.loading" => "Loading folder...",
        "view.filter_prefix" => "Filter",
        "view.tag_prefix" => "Tag",
        "kind.folder" => "Folder",
        "kind.file" => "File",
        "kind.symlink" => "Shortcut / Link",

        // Git Status
        "git.modified" => "Modified",
        "git.added" => "Added",
        "git.untracked" => "Untracked",
        "git.deleted" => "Deleted",
        "git.renamed" => "Renamed",
        "git.conflicted" => "Conflicted",
        "git.ignored" => "Ignored",
        "git.clean" => "Clean",

        // Themes
        "theme.label" => "Theme",
        "theme.dark" => "Obsidian Dark",
        "theme.light" => "Fluent Light",
        "theme.mocha" => "Catppuccin Mocha",
        "theme.nord" => "Nord",
        "theme.hc" => "High Contrast",

        // Density
        "density.label" => "Density",
        "density.compact" => "Compact",
        "density.default" => "Default",
        "density.comfortable" => "Comfortable",

        // Language
        "lang.label" => "Language",

        // Tags
        "tag.red" => "Red",
        "tag.orange" => "Orange",
        "tag.yellow" => "Yellow",
        "tag.green" => "Green",
        "tag.blue" => "Blue",
        "tag.purple" => "Purple",
        "tag.gray" => "Gray",
        "tag.clear" => "Clear Tag",

        // Preview & Quick Look
        "preview.title" => "Preview",
        "preview.empty" => "Select a file to preview",
        "preview.loading" => "Loading preview...",
        "preview.binary" => "Binary Hex Preview",
        "preview.archive" => "Archive Contents",
        "preview.dir" => "Directory Summary",
        "preview.items" => "Items",
        "preview.lines" => "lines",

        // Command Palette
        "palette.placeholder" => "Type a command or search actions...",
        "palette.empty" => "No matching commands",
        "palette.cat.navigation" => "Navigation",
        "palette.cat.file" => "File",
        "palette.cat.view" => "View",
        "palette.cat.tools" => "Tools",
        "palette.cat.theme" => "Theme",
        "palette.cat.workspace" => "Workspace",

        // Deep Search
        "search.title" => "Parallel Deep Search & Content Grep",
        "search.name_pattern" => "Filename pattern",
        "search.content_pattern" => "Content regex / text (optional)",
        "search.root" => "Search root",
        "search.respect_gitignore" => "Respect .gitignore",
        "search.regex" => "Use Regex",
        "search.start" => "Search",
        "search.stop" => "Stop",
        "search.hits" => "hits",

        // Treemap
        "treemap.title" => "Disk Usage Squarified Treemap",
        "treemap.scan" => "Scan Folder",
        "treemap.scanning" => "Scanning disk usage...",
        "treemap.up" => "Level Up",

        // Batch Rename & Inline Rename
        "rename.title" => "Batch Rename Studio",
        "rename.find" => "Find",
        "rename.replace" => "Replace",
        "rename.template" => "Template ({name}, {ext}, {counter:03})",
        "rename.case" => "Case Transform",
        "rename.regex" => "Regex",
        "rename.original" => "Original Name",
        "rename.new_name" => "New Name",
        "rename.status" => "Status",
        "rename.apply" => "Apply Rename",
        "rename.collision" => "Collision",
        "rename.invalid" => "Invalid Name",
        "rename.ok" => "Ready",
        "rename.err.empty" => "Name cannot be empty",
        "rename.err.invalid_chars" => "Contains invalid characters (<>:\"/\\|?*)",
        "rename.err.reserved_name" => "Reserved Windows device name",
        "rename.err.trailing_dot_space" => "Name cannot end with a dot or space",
        "rename.err.collision" => "An item with this name already exists",

        // Duplicates
        "dup.title" => "3-Stage BLAKE3 Duplicate Finder",
        "dup.scan" => "Find Duplicates",
        "dup.min_size" => "Min size (KB)",
        "dup.keep_oldest" => "Select All Except Oldest",
        "dup.keep_newest" => "Select All Except Newest",
        "dup.trash_selected" => "Trash Selected",
        "dup.wasted" => "Reclaimable space",

        // Archive
        "archive.title" => "ZIP Archive Manager",
        "archive.create_title" => "Create ZIP Archive",
        "archive.filename_prompt" => "Archive filename (.zip):",
        "archive.extract_to" => "Extract To",
        "archive.extract_all" => "Extract All",
        "archive.extract_here" => "Extract Here",
        "archive.extract_subdir" => "Extract to Subfolder",
        "archive.create" => "Create ZIP",
        "archive.entries" => "Entries",
        "archive.select_all" => "Select All",
        "archive.clear_selection" => "Clear Selection",
        "archive.filter_placeholder" => "Filter archive entries...",
        "archive.browse_dest" => "Browse...",
        "archive.overwrite_policy" => "If files exist",

        // Directory Diff
        "diff.title" => "Dual-Pane Directory Diff & Sync",
        "diff.compare" => "Compare Panes",
        "diff.recursive" => "Recursive",
        "diff.verify_hash" => "Verify BLAKE3",
        "diff.sync_lr" => "Copy Left -> Right",
        "diff.sync_rl" => "Copy Right -> Left",
        "diff.same" => "Same",
        "diff.left_only" => "Left Only",
        "diff.right_only" => "Right Only",
        "diff.newer_left" => "Newer Left",
        "diff.newer_right" => "Newer Right",
        "diff.different" => "Different",

        // Transfer & Conflicts & Drag-and-Drop
        "transfer.queue" => "Transfers",
        "transfer.idle" => "Idle",
        "transfer.pause" => "Pause",
        "transfer.resume" => "Resume",
        "transfer.cancel" => "Cancel",
        "transfer.clear_completed" => "Clear Completed",
        "transfer.open_dest" => "Open Destination",
        "transfer.active_count" => "{count} active",
        "transfer.empty" => "No transfers in queue",
        "transfer.kind.copy" => "Copy",
        "transfer.kind.move" => "Move",
        "transfer.kind.delete" => "Delete",
        "transfer.kind.extract" => "Extract",
        "transfer.state.queued" => "Queued",
        "transfer.state.running" => "Running",
        "transfer.state.paused" => "Paused",
        "transfer.state.waiting_conflict" => "Waiting on Conflict",
        "transfer.state.completed" => "Completed",
        "transfer.state.cancelled" => "Cancelled",
        "transfer.state.failed" => "Failed",
        "conflict.title" => "File Conflict",
        "conflict.message" => "Destination file already exists:",
        "conflict.overwrite" => "Overwrite",
        "conflict.skip" => "Skip",
        "conflict.rename_auto" => "Keep Both (Auto-Rename)",
        "conflict.apply_all" => "Apply to all conflicts in this transfer",
        "conflict.pending_count" => "{count} conflict(s) pending",
        "conflict.source" => "Source",
        "conflict.destination" => "Destination",
        "dnd.copy_items" => "Copy {count} item(s)",
        "dnd.move_items" => "Move {count} item(s)",

        // Modals, Properties & Undo History
        "modal.confirm" => "Confirm",
        "modal.cancel" => "Cancel",
        "modal.close" => "Close",
        "modal.save" => "Save",
        "modal.create" => "Create",
        "modal.delete_title" => "Confirm Deletion",
        "modal.delete_trash_msg" => "Move selected items to Recycle Bin?",
        "modal.delete_perm_msg" => "Permanently delete selected items? This cannot be undone!",
        "modal.new_folder_prompt" => "Folder name:",
        "modal.new_file_prompt" => "File name:",
        "modal.rename_prompt" => "New name:",
        "modal.workspace_prompt" => "Workspace name:",
        "props.location" => "Location",
        "props.size" => "Size",
        "props.created" => "Created",
        "props.modified" => "Modified",
        "props.attributes" => "Attributes",
        "props.compute_hashes" => "Compute Checksums",
        "props.multi_title" => "Multiple Items Properties",
        "props.selected_count" => "{count} items selected",
        "props.total_size" => "Total Size",
        "props.files_dirs_count" => "{files} files, {dirs} folders",
        "props.symlink_target" => "Link Target",
        "props.verify_hash" => "Verify Hash",
        "props.verify_hash_placeholder" => "Paste CRC32, SHA256, or BLAKE3 to compare...",
        "props.hash_match" => "Match confirmed",
        "props.hash_mismatch" => "Does not match computed checksums",
        "props.tag" => "Color Tag",
        "undo.history" => "Undo / Redo History",
        "undo.empty" => "No recent operations",
        "undo.none_left" => "Nothing to undo",
        "redo.none_left" => "Nothing to redo",

        // Settings Studio
        "settings.title" => "Settings",
        "settings.search_placeholder" => "Filter settings...",
        "settings.reset_section" => "Reset Section",
        "settings.reset_all" => "Reset All to Defaults",
        "settings.reset_confirm" => "Reset all preferences to factory defaults?",
        "settings.export" => "Export Config (.toml)...",
        "settings.import" => "Import Config (.toml)...",
        "settings.open_config_folder" => "Open Config Folder",
        "settings.clear_thumb_cache" => "Clear Thumbnail Cache",
        "settings.clear_recent_paths" => "Clear Recent Paths",
        "settings.config_path" => "Config File",

        // Settings Sections
        "settings.sec.general" => "General & Startup",
        "settings.sec.appearance" => "Appearance",
        "settings.sec.browsing" => "Browsing & Views",
        "settings.sec.file_ops" => "File Ops & Safety",
        "settings.sec.performance" => "Performance & Cache",
        "settings.sec.preview_terminal" => "Preview & Terminal",
        "settings.sec.shortcuts" => "Keyboard Shortcuts",
        "settings.sec.system" => "System & Config",
        "settings.sec.about" => "About",

        // Settings Fields: General & Startup
        "settings.startup_mode" => "On startup",
        "settings.startup.last_session" => "Restore last session",
        "settings.startup.home" => "Open Home folder",
        "settings.startup.custom_path" => "Open custom path",
        "settings.startup.workspace" => "Load workspace",
        "settings.startup_path" => "Startup folder path",
        "settings.startup_workspace" => "Startup workspace name",
        "settings.restore_tabs" => "Restore open tabs on startup",
        "settings.remember_window_size" => "Remember window size on exit",
        "settings.single_instance" => "Single window instance",

        // Settings Fields: Appearance
        "settings.custom_accent" => "Custom accent color",
        "settings.reset_accent" => "Use theme accent",
        "settings.font_scale" => "UI font scale",
        "settings.folder_icons_color" => "Colored folder icons",
        "settings.inline_size_bars" => "Show inline size bars in Details view",
        "settings.status_latency" => "Show scan latency in status bar",
        "settings.compact_tab_titles" => "Compact tab titles",

        // Settings Fields: Browsing & Views
        "settings.default_view" => "Default view mode",
        "settings.click_mode" => "Click behavior",
        "settings.click.double" => "Double-click to open",
        "settings.click.single" => "Single-click to open",
        "settings.backspace_action" => "Backspace key action",
        "settings.backspace.history_back" => "Navigate back in history",
        "settings.backspace.navigate_up" => "Go to parent folder",
        "settings.default_sort_col" => "Default sort column",
        "settings.default_sort_dir" => "Default sort direction",
        "settings.sort_asc" => "Ascending",
        "settings.sort_desc" => "Descending",
        "settings.folders_first" => "Sort folders before files",
        "settings.natural_sort" => "Natural numeric sorting (file2 < file10)",
        "settings.show_hidden" => "Show hidden files",
        "settings.show_system_files" => "Show protected OS system files",
        "settings.show_extensions" => "Show file extensions",
        "settings.date_format" => "Date & time format",
        "settings.date.iso24h" => "ISO 24-hour (2026-12-03 14:30)",
        "settings.date.relative" => "Relative (5m ago)",
        "settings.date.local_short" => "Local short",
        "settings.visible_columns" => "Visible Details columns",
        "settings.open_archives_internally" => "Open archives inside VeloFM on Enter/double-click",

        // Settings Fields: File Ops & Safety
        "settings.confirm_delete" => "Confirm before moving to Recycle Bin",
        "settings.confirm_permanent_delete" => "Confirm before permanent deletion",
        "settings.default_delete_permanent" => "Delete key permanently deletes by default",
        "settings.default_conflict_policy" => "Default file conflict policy",
        "settings.conflict.ask" => "Ask every time",
        "settings.conflict.overwrite_newer" => "Overwrite if source is newer",
        "settings.conflict.skip" => "Skip existing files",
        "settings.conflict.rename_auto" => "Keep both (auto-rename)",
        "settings.drag_drop_policy" => "Default drag-and-drop action",
        "settings.dnd.auto_volume" => "Auto (Move same drive, Copy across drives)",
        "settings.dnd.always_copy" => "Always Copy",
        "settings.dnd.always_move" => "Always Move",
        "settings.undo_history_limit" => "Undo history limit",
        "settings.calc_dir_size_props" => "Auto-calculate folder size in Properties",

        // Settings Fields: Performance & Cache
        "settings.enable_thumbnails" => "Enable image thumbnails in Grid view",
        "settings.thumb_max_mb" => "Max image size for thumbnails (MB)",
        "settings.thumb_cache_cap" => "Thumbnail cache capacity (items)",
        "settings.auto_folder_sizes" => "Automatic folder sizes",
        "settings.folder_sizes.off" => "Off (manual only)",
        "settings.folder_sizes.visible_small" => "Visible small folders only",
        "settings.folder_sizes.always" => "Always calculate in background",
        "settings.enable_dir_watcher" => "Watch active directories for changes",
        "settings.watcher_debounce_ms" => "Watcher debounce delay (ms)",
        "settings.enable_git_status" => "Detect Git branch & file status",
        "settings.skip_cloud_placeholders" => "Skip downloading cloud-only placeholders (OneDrive)",

        // Settings Fields: Preview & Terminal
        "settings.preview_max_kb" => "Max text preview size (KB)",
        "settings.preview_markdown_rendered" => "Render Markdown preview by default",
        "settings.preview_hex_fallback" => "Show hex dump fallback for binary files",
        "settings.syntax_theme" => "Syntax highlighting theme",
        "settings.external_terminal" => "External terminal application",
        "settings.terminal.auto_wt" => "Auto (Windows Terminal / PowerShell)",
        "settings.terminal.pwsh" => "PowerShell 7 (pwsh)",
        "settings.terminal.powershell" => "Windows PowerShell",
        "settings.terminal.cmd" => "Command Prompt (cmd.exe)",
        "settings.terminal.custom" => "Custom command",
        "settings.custom_terminal_cmd" => "Custom terminal command",
        "settings.external_editor" => "External editor command",
        "settings.terminal_default_height" => "Default PowerShell drawer height (px)",

        // Settings Fields: System & About
        "settings.default_explorer" => "Default Windows File Manager",
        "settings.set_default_explorer" => "Set VeloFM as Default File Explorer",
        "settings.restore_explorer" => "Restore Windows File Explorer",
        "settings.context_menu" => "Windows folder right-click menu",
        "settings.start_menu_shortcut" => "Create Start Menu shortcut",
        "settings.status_active" => "Enabled",
        "settings.status_inactive" => "Disabled",
        "settings.about.version" => "Version",
        "settings.about.arch" => "Architecture",
        "settings.about.memory" => "Memory Usage",
        "settings.about.config_file" => "Configuration Path",

        // Shortcuts
        "shortcut.cat.global" => "Global & Search",
        "shortcut.cat.navigation" => "Navigation",
        "shortcut.cat.selection" => "Selection",
        "shortcut.cat.file_ops" => "File Operations",
        "shortcut.cat.tabs_panes" => "Tabs & Panes",
        "shortcut.cat.tools" => "Power Tools",
        "shortcut.cat.terminal" => "Terminal",
        "shortcut.all_categories" => "All Categories",
        "shortcut.search_placeholder" => "Search shortcuts...",
        "shortcut.focus_filter" => "Focus inline filter",
        "shortcut.edit_path" => "Edit path bar",
        "shortcut.move_cursor" => "Move cursor / selection",
        "shortcut.cursor_edge" => "Jump to first / last item",
        "shortcut.page_nav" => "Page Up / Page Down",
        "shortcut.toggle_cursor_sel" => "Toggle selection at cursor",
        "shortcut.clear_or_close" => "Clear filter/selection or close overlay",
        "shortcut.clipboard_ops" => "Copy / Cut / Paste",
        "shortcut.pane_transfer" => "Copy / Move to other pane",
        "shortcut.delete_ops" => "Trash / Permanent delete",
        "shortcut.undo_redo" => "Undo / Redo",
        "shortcut.context_menu" => "Open item context menu",
        "shortcut.cycle_tabs" => "Next / Previous tab",
        "shortcut.switch_pane" => "Switch active pane",
        "shortcut.view_modes" => "Details / Grid / Compact view",

        // Terminal Drawer
        "terminal.title" => "Quick PowerShell",
        "terminal.placeholder" => "Enter PowerShell command and press Enter...",
        "terminal.clear" => "Clear",
        "terminal.run" => "Run",
        "terminal.external" => "External Terminal",
        "terminal.expand" => "Expand panel",
        "terminal.restore" => "Restore panel size",
        "terminal.copy" => "Copy",
        "terminal.running" => "Running...",

        // Status Bar
        "status.items" => "items",
        "status.selected" => "selected",
        "status.free" => "Free",
        "status.empty_dir" => "This folder is empty",
        "status.cut" => "cut",
        "status.copied" => "copied",

        // File Shelf
        "shelf.copy_here" => "Copy All Here",
        "shelf.move_here" => "Move All Here",
        "shelf.zip_here" => "ZIP Here",
        "shelf.clear" => "Clear",
        "shelf.empty" => "Shelf is empty (Ctrl+Shift+B to stage files)",
        "drop.overlay" => "Drop files to copy here (hold Shift to move)",

        // Toasts
        "toast.copied_items" => "Copied {count} item(s) to clipboard",
        "toast.cut_items" => "Cut {count} item(s) to clipboard",
        "toast.copied_paths" => "Copied {count} path(s)",
        "toast.copied_names" => "Copied {count} name(s)",
        "toast.folder_created" => "Created folder: {name}",
        "toast.file_created" => "Created file: {name}",
        "toast.renamed" => "Renamed to: {name}",
        "toast.deleted" => "Deleted {count} item(s)",
        "toast.trashed" => "Moved {count} item(s) to Recycle Bin",
        "toast.restored" => "Restored {count} item(s)",
        "toast.config_exported" => "Configuration exported to {path}",
        "toast.config_imported" => "Configuration imported from {path}",
        "toast.config_reset" => "Settings reset to defaults",
        "toast.cache_cleared" => "Thumbnail cache cleared",
        "toast.recent_cleared" => "Recent paths cleared",
        "toast.pinned" => "Pinned: {name}",
        "toast.unpinned" => "Unpinned: {name}",
        "toast.workspace_saved" => "Saved workspace: {name}",
        "toast.workspace_deleted" => "Deleted workspace: {name}",

        // Errors
        "err.access_denied" => "Access denied",
        "err.not_found" => "Path not found",
        "err.zip_slip" => "Unsafe archive path blocked (zip-slip protection)",
        "err.already_exists" => "An item with that name already exists",
        "err.invalid_name" => "Invalid file or folder name",
        "err.io_failed" => "Filesystem operation failed: {detail}",

        _ => key,
    }
}

fn tr_str(key: &'static str) -> &'static str {
    match key {
        // App & Navigation
        "app.title" => "VeloFM",
        "nav.back" => "Geri",
        "nav.forward" => "İleri",
        "nav.up" => "Yukarı",
        "nav.refresh" => "Yenile",
        "nav.home" => "Başlangıç",
        "nav.address_placeholder" => "Klasör yolu girin...",
        "nav.filter_placeholder" => "Filtrele (Ctrl+F)...",

        // Toolbar & Context Actions
        "action.new_folder" => "Yeni Klasör",
        "action.new_file" => "Yeni Dosya",
        "action.copy" => "Kopyala",
        "action.cut" => "Kes",
        "action.paste" => "Yapıştır",
        "action.paste_into_folder" => "Klasörün İçine Yapıştır",
        "action.rename" => "Yeniden Adlandır",
        "action.delete" => "Sil",
        "action.delete_perm" => "Kalıcı Olarak Sil",
        "action.properties" => "Özellikler",
        "action.open" => "Aç",
        "action.open_with" => "Birlikte Aç...",
        "action.open_selected_with" => "Seçileni Birlikte Aç...",
        "action.open_admin" => "Yönetici Olarak Çalıştır",
        "action.open_terminal" => "PowerShell Paneli",
        "action.open_editor" => "Harici Düzenleyicide Aç",
        "action.reveal_explorer" => "Windows Gezgini'nde Göster",
        "action.copy_path" => "Yolu Kopyala",
        "action.undo" => "Geri Al",
        "action.redo" => "Yinele",
        "action.select_all" => "Tümünü Seç",
        "action.select_none" => "Seçimi Temizle",
        "action.clear_selection" => "Seçimi Temizle",
        "action.clear_filter" => "Satır İçi Filtreyi Temizle",
        "action.dual_pane" => "Çift Panel",
        "action.preview" => "Önizleme",
        "action.quick_look" => "Hızlı Bakış",
        "action.command_palette" => "Komut Paleti",
        "action.hidden_files" => "Gizli Dosyalar",
        "action.extensions" => "Uzantılar",
        "action.settings" => "Ayarlar",
        "action.shortcuts" => "Kısayollar",
        "action.pin" => "Hızlı Erişime Sabitle",
        "action.unpin" => "Sabitlemeyi Kaldır",
        "action.copy_to_other" => "Diğer Panele Kopyala",
        "action.move_to_other" => "Diğer Panele Taşı",
        "action.duplicate_items" => "Çoğalt",
        "action.batch_rename" => "Toplu Yeniden Adlandır...",
        "action.compute_folder_size" => "Klasör Boyutunu Hesapla",
        "action.invert_selection" => "Seçimi Tersine Çevir",
        "action.open_new_tab" => "Yeni Sekmede Aç",
        "action.open_other_pane" => "Diğer Panelde Aç",
        "action.copy_name" => "Adını Kopyala",
        "action.add_to_shelf" => "Dosya Rafına Ekle",
        "context.open_with_velofm" => "VeloFM ile Aç",

        // Tabs & Breadcrumbs
        "tab.new" => "Yeni Sekme",
        "tab.duplicate" => "Sekmeyi Çoğalt",
        "tab.close" => "Sekmeyi Kapat",
        "tab.close_others" => "Diğer Sekmeleri Kapat",
        "tab.close_right" => "Sağdaki Sekmeleri Kapat",
        "tab.reopen" => "Kapatılan Sekmeyi Aç",
        "tab.copy_path" => "Sekme Yolunu Kopyala",
        "tab.open_other_pane" => "Diğer Panelde Aç",
        "tab.next" => "Sonraki Sekme",
        "tab.prev" => "Önceki Sekme",
        "breadcrumb.copy_path" => "Klasör Yolunu Kopyala",
        "breadcrumb.open_new_tab" => "Yeni Sekmede Aç",
        "breadcrumb.open_other_pane" => "Diğer Panelde Aç",
        "breadcrumb.open_terminal" => "Harici Terminalde Aç",
        "breadcrumb.edit_path" => "Adresi Düzenle (Ctrl+L)",
        "breadcrumb.siblings" => "Kardeş Klasörler",

        // Tools
        "tool.treemap" => "Disk Kullanımı Treemap",
        "tool.batch_rename" => "Toplu Yeniden Adlandırma",
        "tool.search" => "Derin Arama ve İçerik Tarama",
        "tool.duplicates" => "Yinelenen Dosya Bulucu",
        "tool.archive" => "ZIP Arşiv Yöneticisi",
        "tool.dir_diff" => "Klasör Karşılaştırma ve Eşitleme",
        "tool.hashes" => "Sağlama Toplamları (CRC32/SHA256/BLAKE3)",
        "tool.compress_zip" => "ZIP Olarak Sıkıştır...",
        "tool.extract_zip" => "ZIP Buraya Çıkar",
        "tool.quick_jump" => "Hızlı Klasör Geçişi",
        "tool.shelf" => "Dosya Rafı (Staging)",
        "tool.folder_sizes" => "Klasör Boyutlarını Hesapla",

        // Sidebar
        "sidebar.quick_access" => "HIZLI ERİŞİM",
        "sidebar.pinned" => "SABİTLENENLER",
        "sidebar.drives" => "SÜRÜCÜLER",
        "sidebar.tree" => "KLASÖR AĞACI",
        "sidebar.tags" => "RENK ETİKETLERİ",
        "sidebar.workspaces" => "ÇALIŞMA ALANLARI",
        "sidebar.save_workspace" => "Çalışma Alanını Kaydet",
        "sidebar.delete_workspace" => "Çalışma Alanını Sil",
        "sidebar.empty_pinned" => "Sabitlenmiş klasör yok",
        "sidebar.empty_workspaces" => "Kayıtlı çalışma alanı yok",
        "sidebar.drive_fallback" => "Sürücü",
        "sidebar.local_disk" => "Yerel Disk",
        "sidebar.free_of" => "{free} boş / {total}",
        "sidebar.recycle_bin" => "Geri Dönüşüm Kutusu",
        "sidebar.empty_recycle_bin" => "Geri Dönüşüm Kutusunu Boşalt",
        "sidebar.restore_recycle" => "Seçilenleri Geri Yükle",
        "sidebar.collapse" => "Kenar Çubuğunu Daralt",
        "sidebar.expand" => "Kenar Çubuğunu Genişlet",

        // Known Folders
        "folder.desktop" => "Masaüstü",
        "folder.downloads" => "İndirilenler",
        "folder.documents" => "Belgeler",
        "folder.pictures" => "Resimler",
        "folder.music" => "Müzik",
        "folder.videos" => "Videolar",
        "folder.home" => "Kullanıcı Klasörü",

        // Columns & Views
        "col.name" => "Ad",
        "col.size" => "Boyut",
        "col.modified" => "Değiştirme Tarihi",
        "col.type" => "Tür",
        "col.ext" => "Uzantı",
        "col.git" => "Git",
        "col.tag" => "Etiket",
        "view.details" => "Ayrıntılar",
        "view.grid" => "Izgara",
        "view.compact" => "Kompakt",
        "view.empty_hint" => "Buraya dosya bırakın veya klasör oluşturmak için Ctrl+Shift+N tuşlarına basın",
        "view.loading" => "Klasör yükleniyor...",
        "view.filter_prefix" => "Filtre",
        "view.tag_prefix" => "Etiket",
        "kind.folder" => "Klasör",
        "kind.file" => "Dosya",
        "kind.symlink" => "Kısayol / Bağlantı",

        // Git Status
        "git.modified" => "Değiştirildi",
        "git.added" => "Eklendi",
        "git.untracked" => "İzlenmiyor",
        "git.deleted" => "Silindi",
        "git.renamed" => "Yeniden Adlandırıldı",
        "git.conflicted" => "Çakışmalı",
        "git.ignored" => "Yoksayıldı",
        "git.clean" => "Temiz",

        // Themes
        "theme.label" => "Tema",
        "theme.dark" => "Obsidyen Koyu",
        "theme.light" => "Fluent Açık",
        "theme.mocha" => "Catppuccin Mocha",
        "theme.nord" => "Nord",
        "theme.hc" => "Yüksek Kontrast",

        // Density
        "density.label" => "Yoğunluk",
        "density.compact" => "Sıkı",
        "density.default" => "Varsayılan",
        "density.comfortable" => "Rahat",

        // Language
        "lang.label" => "Dil",

        // Tags
        "tag.red" => "Kırmızı",
        "tag.orange" => "Turuncu",
        "tag.yellow" => "Sarı",
        "tag.green" => "Yeşil",
        "tag.blue" => "Mavi",
        "tag.purple" => "Mor",
        "tag.gray" => "Gri",
        "tag.clear" => "Etiketi Temizle",

        // Preview & Quick Look
        "preview.title" => "Önizleme",
        "preview.empty" => "Önizlemek için bir dosya seçin",
        "preview.loading" => "Önizleme yükleniyor...",
        "preview.binary" => "İkili Hex Önizleme",
        "preview.archive" => "Arşiv İçeriği",
        "preview.dir" => "Klasör Özeti",
        "preview.items" => "Öğeler",
        "preview.lines" => "satır",

        // Command Palette
        "palette.placeholder" => "Komut yazın veya işlem arayın...",
        "palette.empty" => "Eşleşen komut bulunamadı",
        "palette.cat.navigation" => "Gezinme",
        "palette.cat.file" => "Dosya",
        "palette.cat.view" => "Görünüm",
        "palette.cat.tools" => "Araçlar",
        "palette.cat.theme" => "Tema",
        "palette.cat.workspace" => "Çalışma Alanı",

        // Deep Search
        "search.title" => "Paralel Derin Arama ve İçerik Tarama",
        "search.name_pattern" => "Dosya adı deseni",
        "search.content_pattern" => "İçerik regex / metin (isteğe bağlı)",
        "search.root" => "Arama kökü",
        "search.respect_gitignore" => ".gitignore kurallarına uy",
        "search.regex" => "Regex Kullan",
        "search.start" => "Ara",
        "search.stop" => "Durdur",
        "search.hits" => "sonuç",

        // Treemap
        "treemap.title" => "Disk Kullanımı Treemap",
        "treemap.scan" => "Klasörü Tara",
        "treemap.scanning" => "Disk kullanımı taranıyor...",
        "treemap.up" => "Üst Klasör",

        // Batch Rename & Inline Rename
        "rename.title" => "Toplu Yeniden Adlandırma Stüdyosu",
        "rename.find" => "Bul",
        "rename.replace" => "Değiştir",
        "rename.template" => "Şablon ({name}, {ext}, {counter:03})",
        "rename.case" => "Büyük/Küçük Harf",
        "rename.regex" => "Regex",
        "rename.original" => "Mevcut Ad",
        "rename.new_name" => "Yeni Ad",
        "rename.status" => "Durum",
        "rename.apply" => "Uygula",
        "rename.collision" => "Çakışma",
        "rename.invalid" => "Geçersiz Ad",
        "rename.ok" => "Hazır",
        "rename.err.empty" => "Ad boş olamaz",
        "rename.err.invalid_chars" => "Geçersiz karakter içeriyor (<>:\"/\\|?*)",
        "rename.err.reserved_name" => "Ayrılmış Windows aygıt adı",
        "rename.err.trailing_dot_space" => "Ad nokta veya boşluk ile bitemez",
        "rename.err.collision" => "Bu adda bir öğe zaten var",

        // Duplicates
        "dup.title" => "3 Aşamalı BLAKE3 Yinelenen Dosya Bulucu",
        "dup.scan" => "Yinelenenleri Bul",
        "dup.min_size" => "En küçük boyut (KB)",
        "dup.keep_oldest" => "En Eski Hariç Seç",
        "dup.keep_newest" => "En Yeni Hariç Seç",
        "dup.trash_selected" => "Seçilenleri Çöp Kutusuna Taşı",
        "dup.wasted" => "Kazanılacak alan",

        // Archive
        "archive.title" => "ZIP Arşiv Yöneticisi",
        "archive.create_title" => "ZIP Arşivi Oluştur",
        "archive.filename_prompt" => "Arşiv dosya adı (.zip):",
        "archive.extract_to" => "Çıkarılacak Klasör",
        "archive.extract_all" => "Tümünü Çıkar",
        "archive.extract_here" => "Buraya Çıkar",
        "archive.extract_subdir" => "Alt Klasöre Çıkar",
        "archive.create" => "ZIP Oluştur",
        "archive.entries" => "Öğeler",
        "archive.select_all" => "Tümünü Seç",
        "archive.clear_selection" => "Seçimi Temizle",
        "archive.filter_placeholder" => "Arşiv öğelerini filtrele...",
        "archive.browse_dest" => "Gözat...",
        "archive.overwrite_policy" => "Dosya mevcutsa",

        // Directory Diff
        "diff.title" => "Çift Panel Klasör Karşılaştırma ve Eşitleme",
        "diff.compare" => "Panelleri Karşılaştır",
        "diff.recursive" => "Alt Klasörler Dahil",
        "diff.verify_hash" => "BLAKE3 Doğrula",
        "diff.sync_lr" => "Sol -> Sağ Kopyala",
        "diff.sync_rl" => "Sağ -> Sol Kopyala",
        "diff.same" => "Aynı",
        "diff.left_only" => "Yalnız Solda",
        "diff.right_only" => "Yalnız Sağda",
        "diff.newer_left" => "Soldaki Yeni",
        "diff.newer_right" => "Sağdaki Yeni",
        "diff.different" => "Farklı",

        // Transfer & Conflicts & Drag-and-Drop
        "transfer.queue" => "Aktarımlar",
        "transfer.idle" => "Boşta",
        "transfer.pause" => "Duraklat",
        "transfer.resume" => "Sürdür",
        "transfer.cancel" => "İptal",
        "transfer.clear_completed" => "Tamamlananları Temizle",
        "transfer.open_dest" => "Hedef Klasörü Aç",
        "transfer.active_count" => "{count} etkin",
        "transfer.empty" => "Kuyrukta aktarım yok",
        "transfer.kind.copy" => "Kopyalama",
        "transfer.kind.move" => "Taşıma",
        "transfer.kind.delete" => "Silme",
        "transfer.kind.extract" => "Arşiv Çıkarma",
        "transfer.state.queued" => "Kuyrukta",
        "transfer.state.running" => "Çalışıyor",
        "transfer.state.paused" => "Duraklatıldı",
        "transfer.state.waiting_conflict" => "Çakışma Bekleniyor",
        "transfer.state.completed" => "Tamamlandı",
        "transfer.state.cancelled" => "İptal Edildi",
        "transfer.state.failed" => "Başarısız",
        "conflict.title" => "Dosya Çakışması",
        "conflict.message" => "Hedef dosya zaten mevcut:",
        "conflict.overwrite" => "Üzerine Yaz",
        "conflict.skip" => "Atla",
        "conflict.rename_auto" => "İkisini de Koru (Otomatik Adlandır)",
        "conflict.apply_all" => "Bu aktarımdaki tüm çakışmalara uygula",
        "conflict.pending_count" => "{count} çakışma bekliyor",
        "conflict.source" => "Kaynak",
        "conflict.destination" => "Hedef",
        "dnd.copy_items" => "{count} öğeyi kopyala",
        "dnd.move_items" => "{count} öğeyi taşı",

        // Modals, Properties & Undo History
        "modal.confirm" => "Onayla",
        "modal.cancel" => "İptal",
        "modal.close" => "Kapat",
        "modal.save" => "Kaydet",
        "modal.create" => "Oluştur",
        "modal.delete_title" => "Silme Onayı",
        "modal.delete_trash_msg" => "Seçili öğeler Geri Dönüşüm Kutusuna taşınsın mı?",
        "modal.delete_perm_msg" => "Seçili öğeler kalıcı olarak silinsin mi? Bu işlem geri alınamaz!",
        "modal.new_folder_prompt" => "Klasör adı:",
        "modal.new_file_prompt" => "Dosya adı:",
        "modal.rename_prompt" => "Yeni ad:",
        "modal.workspace_prompt" => "Çalışma alanı adı:",
        "props.location" => "Konum",
        "props.size" => "Boyut",
        "props.created" => "Oluşturulma",
        "props.modified" => "Değiştirilme",
        "props.attributes" => "Öznitelikler",
        "props.compute_hashes" => "Sağlama Toplamlarını Hesapla",
        "props.multi_title" => "Çoklu Öğe Özellikleri",
        "props.selected_count" => "{count} öğe seçili",
        "props.total_size" => "Toplam Boyut",
        "props.files_dirs_count" => "{files} dosya, {dirs} klasör",
        "props.symlink_target" => "Bağlantı Hedefi",
        "props.verify_hash" => "Sağlama Toplamını Doğrula",
        "props.verify_hash_placeholder" => "Karşılaştırmak için CRC32, SHA256 veya BLAKE3 yapıştırın...",
        "props.hash_match" => "Eşleşme doğrulandı",
        "props.hash_mismatch" => "Hesaplanan toplamlarla eşleşmiyor",
        "props.tag" => "Renk Etiketi",
        "undo.history" => "Geri Al / Yinele Geçmişi",
        "undo.empty" => "Yakın zamanda işlem yok",
        "undo.none_left" => "Geri alınacak işlem yok",
        "redo.none_left" => "Yinelenecek işlem yok",

        // Settings Studio
        "settings.title" => "Ayarlar",
        "settings.search_placeholder" => "Ayarlarda ara...",
        "settings.reset_section" => "Bölümü Sıfırla",
        "settings.reset_all" => "Tümünü Varsayılana Sıfırla",
        "settings.reset_confirm" => "Tüm tercihler fabrika varsayılanlarına sıfırlansın mı?",
        "settings.export" => "Ayarları Dışa Aktar (.toml)...",
        "settings.import" => "Ayarları İçe Aktar (.toml)...",
        "settings.open_config_folder" => "Yapılandırma Klasörünü Aç",
        "settings.clear_thumb_cache" => "Küçük Resim Önbelleğini Temizle",
        "settings.clear_recent_paths" => "Son Yolları Temizle",
        "settings.config_path" => "Yapılandırma Dosyası",

        // Settings Sections
        "settings.sec.general" => "Genel ve Başlangıç",
        "settings.sec.appearance" => "Görünüm",
        "settings.sec.browsing" => "Gezinme ve Görünümler",
        "settings.sec.file_ops" => "Dosya İşlemleri ve Güvenlik",
        "settings.sec.performance" => "Performans ve Önbellek",
        "settings.sec.preview_terminal" => "Önizleme ve Terminal",
        "settings.sec.shortcuts" => "Klavye Kısayolları",
        "settings.sec.system" => "Sistem ve Yapılandırma",
        "settings.sec.about" => "Hakkında",

        // Settings Fields: General & Startup
        "settings.startup_mode" => "Başlangıçta",
        "settings.startup.last_session" => "Son oturumu geri yükle",
        "settings.startup.home" => "Kullanıcı klasörünü aç",
        "settings.startup.custom_path" => "Özel klasör aç",
        "settings.startup.workspace" => "Çalışma alanını yükle",
        "settings.startup_path" => "Başlangıç klasör yolu",
        "settings.startup_workspace" => "Başlangıç çalışma alanı adı",
        "settings.restore_tabs" => "Açık sekmeleri başlangıçta geri yükle",
        "settings.remember_window_size" => "Çıkışta pencere boyutunu hatırla",
        "settings.single_instance" => "Tek pencere örneği",

        // Settings Fields: Appearance
        "settings.custom_accent" => "Özel vurgu rengi",
        "settings.reset_accent" => "Tema vurgusunu kullan",
        "settings.font_scale" => "Arayüz yazı tipi ölçeği",
        "settings.folder_icons_color" => "Renkli klasör simgeleri",
        "settings.inline_size_bars" => "Ayrıntılar görünümünde boyut çubuklarını göster",
        "settings.status_latency" => "Durum çubuğunda tarama süresini göster",
        "settings.compact_tab_titles" => "Kompakt sekme başlıkları",

        // Settings Fields: Browsing & Views
        "settings.default_view" => "Varsayılan görünüm modu",
        "settings.click_mode" => "Tıklama davranışı",
        "settings.click.double" => "Açmak için çift tıkla",
        "settings.click.single" => "Açmak için tek tıkla",
        "settings.backspace_action" => "Backspace tuşu eylemi",
        "settings.backspace.history_back" => "Geçmişte geri git",
        "settings.backspace.navigate_up" => "Üst klasöre çık",
        "settings.default_sort_col" => "Varsayılan sıralama sütunu",
        "settings.default_sort_dir" => "Varsayılan sıralama yönü",
        "settings.sort_asc" => "Artan",
        "settings.sort_desc" => "Azalan",
        "settings.folders_first" => "Klasörleri dosyalardan önce sırala",
        "settings.natural_sort" => "Doğal sayısal sıralama (dosya2 < dosya10)",
        "settings.show_hidden" => "Gizli dosyaları göster",
        "settings.show_system_files" => "Korumalı sistem dosyalarını göster",
        "settings.show_extensions" => "Dosya uzantılarını göster",
        "settings.date_format" => "Tarih ve saat biçimi",
        "settings.date.iso24h" => "ISO 24 saat (2026-12-03 14:30)",
        "settings.date.relative" => "Göreceli (5 dk önce)",
        "settings.date.local_short" => "Yerel kısa",
        "settings.visible_columns" => "Görünür Ayrıntılar sütunları",
        "settings.open_archives_internally" => "Enter/çift tıklamada arşivleri VeloFM içinde aç",

        // Settings Fields: File Ops & Safety
        "settings.confirm_delete" => "Geri Dönüşüm Kutusuna taşımadan önce onay iste",
        "settings.confirm_permanent_delete" => "Kalıcı silmeden önce onay iste",
        "settings.default_delete_permanent" => "Delete tuşu varsayılan olarak kalıcı silsin",
        "settings.default_conflict_policy" => "Varsayılan dosya çakışması politikası",
        "settings.conflict.ask" => "Her seferinde sor",
        "settings.conflict.overwrite_newer" => "Kaynak daha yeniyse üzerine yaz",
        "settings.conflict.skip" => "Mevcut dosyaları atla",
        "settings.conflict.rename_auto" => "İkisini de koru (otomatik adlandır)",
        "settings.drag_drop_policy" => "Varsayılan sürükle-bırak işlemi",
        "settings.dnd.auto_volume" => "Otomatik (Aynı sürücüde taşı, farklıda kopyala)",
        "settings.dnd.always_copy" => "Her zaman kopyala",
        "settings.dnd.always_move" => "Her zaman taşı",
        "settings.undo_history_limit" => "Geri alma geçmişi sınırı",
        "settings.calc_dir_size_props" => "Özelliklerde klasör boyutunu otomatik hesapla",

        // Settings Fields: Performance & Cache
        "settings.enable_thumbnails" => "Izgara görünümünde küçük resimleri etkinleştir",
        "settings.thumb_max_mb" => "Küçük resim için en büyük dosya boyutu (MB)",
        "settings.thumb_cache_cap" => "Küçük resim önbellek kapasitesi (öğe)",
        "settings.auto_folder_sizes" => "Otomatik klasör boyutları",
        "settings.folder_sizes.off" => "Kapalı (yalnızca elle)",
        "settings.folder_sizes.visible_small" => "Yalnızca görünür küçük klasörler",
        "settings.folder_sizes.always" => "Her zaman arka planda hesapla",
        "settings.enable_dir_watcher" => "Etkin klasörlerdeki değişiklikleri izle",
        "settings.watcher_debounce_ms" => "İzleyici birleştirme gecikmesi (ms)",
        "settings.enable_git_status" => "Git dalı ve dosya durumunu algıla",
        "settings.skip_cloud_placeholders" => "Bulut dosyalarını otomatik indirmeyi atla (OneDrive)",

        // Settings Fields: Preview & Terminal
        "settings.preview_max_kb" => "En büyük metin önizleme boyutu (KB)",
        "settings.preview_markdown_rendered" => "Markdown önizlemesini varsayılan olarak biçimli göster",
        "settings.preview_hex_fallback" => "İkili dosyalar için hex dökümü göster",
        "settings.syntax_theme" => "Sözdizimi renklendirme teması",
        "settings.external_terminal" => "Harici terminal uygulaması",
        "settings.terminal.auto_wt" => "Otomatik (Windows Terminal / PowerShell)",
        "settings.terminal.pwsh" => "PowerShell 7 (pwsh)",
        "settings.terminal.powershell" => "Windows PowerShell",
        "settings.terminal.cmd" => "Komut İstemi (cmd.exe)",
        "settings.terminal.custom" => "Özel komut",
        "settings.custom_terminal_cmd" => "Özel terminal komutu",
        "settings.external_editor" => "Harici düzenleyici komutu",
        "settings.terminal_default_height" => "Varsayılan PowerShell paneli yüksekliği (px)",

        // Settings Fields: System & About
        "settings.default_explorer" => "Varsayılan Windows Dosya Gezgini",
        "settings.set_default_explorer" => "VeloFM'i Varsayılan Dosya Gezgini Yap",
        "settings.restore_explorer" => "Windows Dosya Gezgini'ne Geri Dön",
        "settings.context_menu" => "Windows klasör sağ tık menüsü",
        "settings.start_menu_shortcut" => "Başlat Menüsü kısayolu oluştur",
        "settings.status_active" => "Etkin",
        "settings.status_inactive" => "Devre Dışı",
        "settings.about.version" => "Sürüm",
        "settings.about.arch" => "Mimari",
        "settings.about.memory" => "Bellek Kullanımı",
        "settings.about.config_file" => "Yapılandırma Yolu",

        // Shortcuts
        "shortcut.cat.global" => "Genel ve Arama",
        "shortcut.cat.navigation" => "Gezinme",
        "shortcut.cat.selection" => "Seçim",
        "shortcut.cat.file_ops" => "Dosya İşlemleri",
        "shortcut.cat.tabs_panes" => "Sekmeler ve Paneller",
        "shortcut.cat.tools" => "Güçlü Araçlar",
        "shortcut.cat.terminal" => "Terminal",
        "shortcut.all_categories" => "Tüm Kategoriler",
        "shortcut.search_placeholder" => "Kısayol ara...",
        "shortcut.focus_filter" => "Satır içi filtreye odaklan",
        "shortcut.edit_path" => "Adres çubuğunu düzenle",
        "shortcut.move_cursor" => "İmleci / seçimi taşı",
        "shortcut.cursor_edge" => "İlk / son öğeye atla",
        "shortcut.page_nav" => "Sayfa Yukarı / Aşağı",
        "shortcut.toggle_cursor_sel" => "İmleçteki öğenin seçimini değiştir",
        "shortcut.clear_or_close" => "Filtre/seçimi temizle veya pencereyi kapat",
        "shortcut.clipboard_ops" => "Kopyala / Kes / Yapıştır",
        "shortcut.pane_transfer" => "Diğer panele kopyala / taşı",
        "shortcut.delete_ops" => "Çöp kutusu / Kalıcı sil",
        "shortcut.undo_redo" => "Geri Al / Yinele",
        "shortcut.context_menu" => "Öğe sağ tık menüsünü aç",
        "shortcut.cycle_tabs" => "Sonraki / Önceki sekme",
        "shortcut.switch_pane" => "Etkin paneli değiştir",
        "shortcut.view_modes" => "Ayrıntılar / Izgara / Kompakt görünüm",

        // Terminal Drawer
        "terminal.title" => "Hızlı PowerShell",
        "terminal.placeholder" => "PowerShell komutu yazın ve Enter'a basın...",
        "terminal.clear" => "Temizle",
        "terminal.run" => "Çalıştır",
        "terminal.external" => "Harici Terminal",
        "terminal.expand" => "Paneli büyüt",
        "terminal.restore" => "Normal boyuta dön",
        "terminal.copy" => "Kopyala",
        "terminal.running" => "Çalışıyor...",

        // Status Bar
        "status.items" => "öğe",
        "status.selected" => "seçili",
        "status.free" => "Boş",
        "status.empty_dir" => "Bu klasör boş",
        "status.cut" => "kesildi",
        "status.copied" => "kopyalandı",

        // File Shelf
        "shelf.copy_here" => "Buraya Kopyala",
        "shelf.move_here" => "Buraya Taşı",
        "shelf.zip_here" => "Burada ZIP'le",
        "shelf.clear" => "Temizle",
        "shelf.empty" => "Raf boş (dosya eklemek için Ctrl+Shift+B)",
        "drop.overlay" => "Kopyalamak için bırakın (taşımak için Shift basılı tutun)",

        // Toasts
        "toast.copied_items" => "{count} öğe panoya kopyalandı",
        "toast.cut_items" => "{count} öğe kesildi",
        "toast.copied_paths" => "{count} yol kopyalandı",
        "toast.copied_names" => "{count} ad kopyalandı",
        "toast.folder_created" => "Klasör oluşturuldu: {name}",
        "toast.file_created" => "Dosya oluşturuldu: {name}",
        "toast.renamed" => "Yeniden adlandırıldı: {name}",
        "toast.deleted" => "{count} öğe kalıcı olarak silindi",
        "toast.trashed" => "{count} öğe Geri Dönüşüm Kutusuna taşındı",
        "toast.restored" => "{count} öğe geri yüklendi",
        "toast.config_exported" => "Yapılandırma dışa aktarıldı: {path}",
        "toast.config_imported" => "Yapılandırma içe aktarıldı: {path}",
        "toast.config_reset" => "Ayarlar varsayılanlara sıfırlandı",
        "toast.cache_cleared" => "Küçük resim önbelleği temizlendi",
        "toast.recent_cleared" => "Son kullanılan yollar temizlendi",
        "toast.pinned" => "Sabitlendi: {name}",
        "toast.unpinned" => "Sabitleme kaldırıldı: {name}",
        "toast.workspace_saved" => "Çalışma alanı kaydedildi: {name}",
        "toast.workspace_deleted" => "Çalışma alanı silindi: {name}",

        // Errors
        "err.access_denied" => "Erişim engellendi",
        "err.not_found" => "Yol bulunamadı",
        "err.zip_slip" => "Güvensiz arşiv yolu engellendi (zip-slip koruması)",
        "err.already_exists" => "Bu adda bir öğe zaten mevcut",
        "err.invalid_name" => "Geçersiz dosya veya klasör adı",
        "err.io_failed" => "Dosya sistemi işlemi başarısız: {detail}",

        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::config::{
        shortcuts_registry, AutoFolderSizeMode, BackspaceAction, ClickMode, ConflictPolicy,
        DateFormat, DetailsColumn, DragDropPolicy, SettingsSection, ShortcutCategory, StartupMode,
        TerminalApp,
    };

    #[test]
    fn turkish_and_english_return_non_empty() {
        let keys = [
            "app.title",
            "preview.items",
            "action.new_folder",
            "action.paste_into_folder",
            "tab.duplicate",
            "tab.close_others",
            "tab.close_right",
            "breadcrumb.siblings",
            "sidebar.local_disk",
            "col.tag",
            "tool.treemap",
            "tool.batch_rename",
            "transfer.kind.copy",
            "transfer.state.waiting_conflict",
            "conflict.overwrite",
            "archive.create_title",
            "props.multi_title",
            "settings.sec.general",
            "settings.sec.about",
            "rename.err.invalid_chars",
            "err.zip_slip",
        ];
        for key in keys {
            assert_ne!(tr(Language::En, key), key, "missing EN key: {key}");
            assert_ne!(tr(Language::Tr, key), key, "missing TR key: {key}");
        }
    }

    #[test]
    fn all_config_enum_and_shortcut_i18n_keys_exist() {
        for s in SettingsSection::ALL {
            assert_ne!(tr(Language::En, s.i18n_key()), s.i18n_key());
            assert_ne!(tr(Language::Tr, s.i18n_key()), s.i18n_key());
        }
        for c in ShortcutCategory::ALL {
            assert_ne!(tr(Language::En, c.i18n_key()), c.i18n_key());
            assert_ne!(tr(Language::Tr, c.i18n_key()), c.i18n_key());
        }
        for def in shortcuts_registry() {
            assert_ne!(tr(Language::En, def.description_key), def.description_key);
            assert_ne!(tr(Language::Tr, def.description_key), def.description_key);
        }
        for m in StartupMode::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in ClickMode::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in BackspaceAction::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in DateFormat::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in DetailsColumn::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in ConflictPolicy::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in DragDropPolicy::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in AutoFolderSizeMode::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
        for m in TerminalApp::ALL {
            assert_ne!(tr(Language::En, m.i18n_key()), m.i18n_key());
            assert_ne!(tr(Language::Tr, m.i18n_key()), m.i18n_key());
        }
    }

    #[test]
    fn tr_fmt_substitutes_placeholders() {
        assert_eq!(
            tr_fmt(Language::En, "dnd.copy_items", &[("count", "4")]),
            "Copy 4 item(s)"
        );
        assert_eq!(
            tr_fmt(Language::Tr, "dnd.move_items", &[("count", "4")]),
            "4 öğeyi taşı"
        );
    }
}
