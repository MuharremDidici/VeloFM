use crate::model::config::Language;

/// Looks up a localized UI string for `lang` and `key`.
/// Falls back to `key` itself if an unknown key is requested so UI never panics.
pub fn tr(lang: Language, key: &'static str) -> &'static str {
    match lang {
        Language::En => en(key),
        Language::Tr => tr_str(key),
    }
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

        // Toolbar Actions
        "action.new_folder" => "New Folder",
        "action.new_file" => "New File",
        "action.copy" => "Copy",
        "action.cut" => "Cut",
        "action.paste" => "Paste",
        "action.rename" => "Rename",
        "action.delete" => "Delete",
        "action.delete_perm" => "Delete Permanently",
        "action.properties" => "Properties",
        "action.open" => "Open",
        "action.open_with" => "Open With...",
        "action.open_admin" => "Run as Administrator",
        "action.open_terminal" => "PowerShell Drawer",
        "action.copy_path" => "Copy Path",
        "action.undo" => "Undo",
        "action.redo" => "Redo",
        "action.select_all" => "Select All",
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

        // Tools
        "tool.treemap" => "Disk Usage Treemap",
        "tool.batch_rename" => "Batch Rename Studio",
        "tool.search" => "Deep Search & Grep",
        "tool.duplicates" => "Duplicate Finder",
        "tool.archive" => "ZIP Archive Manager",
        "tool.dir_diff" => "Directory Diff & Sync",
        "tool.hashes" => "Checksums (CRC32/SHA256/BLAKE3)",
        "tool.compress_zip" => "Compress to ZIP",
        "tool.extract_zip" => "Extract ZIP Here",

        // Sidebar
        "sidebar.quick_access" => "QUICK ACCESS",
        "sidebar.pinned" => "PINNED",
        "sidebar.drives" => "DRIVES",
        "sidebar.tags" => "COLOR TAGS",
        "sidebar.workspaces" => "WORKSPACES",
        "sidebar.save_workspace" => "Save Workspace",
        "sidebar.empty_pinned" => "No pinned folders",
        "sidebar.empty_workspaces" => "No saved workspaces",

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
        "view.details" => "Details",
        "view.grid" => "Grid",
        "view.compact" => "Compact",
        "kind.folder" => "Folder",
        "kind.file" => "File",
        "kind.symlink" => "Shortcut / Link",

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

        // Batch Rename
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
        "archive.extract_to" => "Extract To",
        "archive.extract_all" => "Extract All",
        "archive.create" => "Create ZIP",
        "archive.entries" => "Entries",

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

        // Transfer & Conflicts
        "transfer.queue" => "Transfers",
        "transfer.idle" => "Idle",
        "transfer.pause" => "Pause",
        "transfer.resume" => "Resume",
        "transfer.cancel" => "Cancel",
        "conflict.title" => "File Conflict",
        "conflict.message" => "Destination file already exists:",
        "conflict.overwrite" => "Overwrite",
        "conflict.skip" => "Skip",
        "conflict.rename_auto" => "Keep Both (Auto-Rename)",
        "conflict.apply_all" => "Apply to all conflicts in this transfer",

        // Modals & Settings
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
        "settings.title" => "Settings",
        "settings.folders_first" => "Sort folders before files",
        "settings.show_hidden" => "Show hidden & system files",
        "settings.show_extensions" => "Show file extensions",
        "settings.confirm_delete" => "Confirm before deleting",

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

        // Power Elevations (Quick Jump, File Shelf, Folder Sizes, Selection)
        "tool.quick_jump" => "Quick Folder Jump",
        "tool.shelf" => "Staging File Shelf",
        "tool.folder_sizes" => "Calculate Folder Sizes",
        "action.invert_selection" => "Invert Selection",
        "action.open_new_tab" => "Open in New Tab",
        "action.copy_name" => "Copy Name(s)",
        "action.add_to_shelf" => "Add to File Shelf",
        "shelf.copy_here" => "Copy All Here",
        "shelf.move_here" => "Move All Here",
        "shelf.zip_here" => "ZIP Here",
        "shelf.clear" => "Clear",
        "shelf.empty" => "Shelf is empty (Ctrl+Shift+B to stage files)",
        "drop.overlay" => "Drop files to copy here (hold Shift to move)",

        // Errors
        "err.access_denied" => "Access denied",
        "err.not_found" => "Path not found",
        "err.zip_slip" => "Unsafe archive path blocked (zip-slip protection)",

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

        // Toolbar Actions
        "action.new_folder" => "Yeni Klasör",
        "action.new_file" => "Yeni Dosya",
        "action.copy" => "Kopyala",
        "action.cut" => "Kes",
        "action.paste" => "Yapıştır",
        "action.rename" => "Yeniden Adlandır",
        "action.delete" => "Sil",
        "action.delete_perm" => "Kalıcı Olarak Sil",
        "action.properties" => "Özellikler",
        "action.open" => "Aç",
        "action.open_with" => "Birlikte Aç...",
        "action.open_admin" => "Yönetici Olarak Çalıştır",
        "action.open_terminal" => "PowerShell Paneli",
        "action.copy_path" => "Yolu Kopyala",
        "action.undo" => "Geri Al",
        "action.redo" => "Yinele",
        "action.select_all" => "Tümünü Seç",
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

        // Tools
        "tool.treemap" => "Disk Kullanımı Treemap",
        "tool.batch_rename" => "Toplu Yeniden Adlandırma",
        "tool.search" => "Derin Arama ve İçerik Tarama",
        "tool.duplicates" => "Yinelenen Dosya Bulucu",
        "tool.archive" => "ZIP Arşiv Yöneticisi",
        "tool.dir_diff" => "Klasör Karşılaştırma ve Eşitleme",
        "tool.hashes" => "Sağlama Toplamları (CRC32/SHA256/BLAKE3)",
        "tool.compress_zip" => "ZIP Olarak Sıkıştır",
        "tool.extract_zip" => "ZIP Buraya Çıkar",

        // Sidebar
        "sidebar.quick_access" => "HIZLI ERİŞİM",
        "sidebar.pinned" => "SABİTLENENLER",
        "sidebar.drives" => "SÜRÜCÜLER",
        "sidebar.tags" => "RENK ETİKETLERİ",
        "sidebar.workspaces" => "ÇALIŞMA ALANLARI",
        "sidebar.save_workspace" => "Çalışma Alanını Kaydet",
        "sidebar.empty_pinned" => "Sabitlenmiş klasör yok",
        "sidebar.empty_workspaces" => "Kayıtlı çalışma alanı yok",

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
        "view.details" => "Ayrıntılar",
        "view.grid" => "Izgara",
        "view.compact" => "Kompakt",
        "kind.folder" => "Klasör",
        "kind.file" => "Dosya",
        "kind.symlink" => "Kısayol / Bağlantı",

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

        // Batch Rename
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
        "archive.extract_to" => "Çıkarılacak Klasör",
        "archive.extract_all" => "Tümünü Çıkar",
        "archive.create" => "ZIP Oluştur",
        "archive.entries" => "Öğeler",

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

        // Transfer & Conflicts
        "transfer.queue" => "Aktarımlar",
        "transfer.idle" => "Boşta",
        "transfer.pause" => "Duraklat",
        "transfer.resume" => "Sürdür",
        "transfer.cancel" => "İptal",
        "conflict.title" => "Dosya Çakışması",
        "conflict.message" => "Hedef dosya zaten mevcut:",
        "conflict.overwrite" => "Üzerine Yaz",
        "conflict.skip" => "Atla",
        "conflict.rename_auto" => "İkisini de Koru (Otomatik Adlandır)",
        "conflict.apply_all" => "Bu aktarımdaki tüm çakışmalara uygula",

        // Modals & Settings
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
        "settings.title" => "Ayarlar",
        "settings.folders_first" => "Klasörleri dosyalardan önce sırala",
        "settings.show_hidden" => "Gizli ve sistem dosyalarını göster",
        "settings.show_extensions" => "Dosya uzantılarını göster",
        "settings.confirm_delete" => "Silmeden önce onay iste",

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

        // Power Elevations (Quick Jump, File Shelf, Folder Sizes, Selection)
        "tool.quick_jump" => "Hızlı Klasör Geçişi",
        "tool.shelf" => "Dosya Rafı (Staging)",
        "tool.folder_sizes" => "Klasör Boyutlarını Hesapla",
        "action.invert_selection" => "Seçimi Tersine Çevir",
        "action.open_new_tab" => "Yeni Sekmede Aç",
        "action.copy_name" => "Adını Kopyala",
        "action.add_to_shelf" => "Dosya Rafına Ekle",
        "shelf.copy_here" => "Buraya Kopyala",
        "shelf.move_here" => "Buraya Taşı",
        "shelf.zip_here" => "Burada ZIP'le",
        "shelf.clear" => "Temizle",
        "shelf.empty" => "Raf boş (dosya eklemek için Ctrl+Shift+B)",
        "drop.overlay" => "Kopyalamak için bırakın (taşımak için Shift basılı tutun)",

        // Errors
        "err.access_denied" => "Erişim engellendi",
        "err.not_found" => "Yol bulunamadı",
        "err.zip_slip" => "Güvensiz arşiv yolu engellendi (zip-slip koruması)",

        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_and_english_return_non_empty() {
        for key in [
            "app.title",
            "action.new_folder",
            "tool.treemap",
            "tool.batch_rename",
            "conflict.overwrite",
            "err.zip_slip",
        ] {
            assert_ne!(tr(Language::En, key), key);
            assert_ne!(tr(Language::Tr, key), key);
        }
    }
}
