#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use egui::{IconData, ViewportBuilder};
use std::sync::Arc;
use velofm::app::VeloApp;
use velofm::model::{load_config, CliOptions};
use velofm::platform::default_handler;

fn attach_parent_console_if_available() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn generate_app_icon() -> IconData {
    let w = 32usize;
    let h = 32usize;
    let mut rgba = vec![0u8; w * h * 4];

    let set_px = |buf: &mut [u8], x: usize, y: usize, col: [u8; 4]| {
        if x < w && y < h {
            let idx = (y * w + x) * 4;
            buf[idx..idx + 4].copy_from_slice(&col);
        }
    };

    let bg = [18, 22, 31, 255];
    let folder_top = [74, 158, 255, 255];
    let folder_body = [44, 120, 224, 255];
    let bolt = [255, 212, 71, 255];

    for y in 0..h {
        for x in 0..w {
            // Rounded square background
            let dx = if x < 4 { 4 - x } else if x >= w - 4 { x - (w - 5) } else { 0 };
            let dy = if y < 4 { 4 - y } else if y >= h - 4 { y - (h - 5) } else { 0 };
            if dx * dx + dy * dy <= 20 {
                set_px(&mut rgba, x, y, bg);
            }
        }
    }

    // Folder tab
    for y in 7..11 {
        for x in 5..15 {
            set_px(&mut rgba, x, y, folder_top);
        }
    }
    // Folder body
    for y in 10..25 {
        for x in 5..27 {
            set_px(&mut rgba, x, y, if y <= 12 { folder_top } else { folder_body });
        }
    }

    // Crisp V / lightning accent in center
    let bolt_pixels = [
        (17, 12), (16, 13), (17, 13), (15, 14), (16, 14),
        (14, 15), (15, 15), (13, 16), (14, 16), (15, 16), (16, 16), (17, 16), (18, 16),
        (15, 17), (16, 17), (17, 17), (15, 18), (16, 18),
        (14, 19), (15, 19), (13, 20), (14, 20), (13, 21),
    ];
    for (x, y) in bolt_pixels {
        set_px(&mut rgba, x, y, bolt);
    }

    IconData {
        rgba,
        width: w as u32,
        height: h as u32,
    }
}

fn is_setup_executable_name() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .is_some_and(|name| name.contains("setup") || name.contains("installer"))
}

fn main() -> eframe::Result<()> {
    std::hint::black_box(velofm::VELOFM_VERSION_MARKER);
    let cli = CliOptions::parse_args();

    // Instant CLI info/update-check modes (no GUI window).
    if cli.show_version {
        attach_parent_console_if_available();
        println!("VeloFM {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if cli.check_update {
        attach_parent_console_if_available();
        let cfg = load_config();
        match velofm::platform::updater::check_for_update(cfg.update_include_prereleases) {
            Ok(velofm::model::UpdateCheckOutcome::UpToDate {
                current_version,
                latest_version,
            }) => {
                println!(
                    "VeloFM {current_version} is up to date (latest release: {latest_version})."
                );
                return Ok(());
            }
            Ok(velofm::model::UpdateCheckOutcome::UpdateAvailable(info)) => {
                println!(
                    "Update available: {} -> {} ({})",
                    env!("CARGO_PKG_VERSION"),
                    info.version,
                    info.html_url
                );
                return Ok(());
            }
            Err(err) => {
                eprintln!("Update check failed: {err}");
                std::process::exit(1);
            }
        }
    }

    // Instant pass-through to Windows Explorer for virtual shell targets (Control Panel, Network, etc.)
    if !cli.explorer_fallback_args.is_empty() {
        let _ = default_handler::launch_windows_explorer_fallback(&cli.explorer_fallback_args);
        return Ok(());
    }

    // CLI management commands for default file manager installation/restoration
    if cli.install_default
        || cli.uninstall_default
        || cli.install_context_menu
        || cli.uninstall_context_menu
        || cli.status_default
    {
        attach_parent_console_if_available();
        let target_lang = cli.lang.unwrap_or_else(|| load_config().language);
        if cli.install_default {
            match default_handler::install_default_file_manager_for_lang(target_lang) {
                Ok(st) => println!(
                    "VeloFM set as default Windows File Manager.\nInstalled exe: {}\nContext menu: {}\nStart menu: {}",
                    st.installed_exe.display(),
                    st.has_context_menu,
                    st.has_start_menu_shortcut
                ),
                Err(e) => {
                    eprintln!("Error: {e}");
                    std::process::exit(1);
                }
            }
        } else if cli.uninstall_default {
            match default_handler::uninstall_default_file_manager() {
                Ok(_) => println!("Restored Windows default File Explorer."),
                Err(e) => {
                    eprintln!("Error: {e}");
                    std::process::exit(1);
                }
            }
        } else if cli.install_context_menu {
            let exe = default_handler::install_binary()
                .unwrap_or_else(|_| std::env::current_exe().unwrap_or_default());
            if let Err(e) = default_handler::install_context_menu_for_lang(&exe, target_lang) {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
            println!("Installed Explorer context menu for {}", exe.display());
        } else if cli.uninstall_context_menu {
            if let Err(e) = default_handler::uninstall_context_menu() {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
            println!("Removed Explorer context menu.");
        } else {
            let st = default_handler::query_status();
            println!(
                "default_explorer={} context_menu={} installed_binary={} start_menu={}",
                st.is_default_explorer,
                st.has_context_menu,
                st.is_installed_binary_present,
                st.has_start_menu_shortcut
            );
        }
        return Ok(());
    }

    if cli.run_uninstall_app {
        let icon = Arc::new(generate_app_icon());
        return velofm::ui::setup_wizard::run_setup_wizard(
            cli,
            velofm::ui::setup_wizard::WizardMode::Uninstall,
            icon,
        );
    }

    let auto_setup_by_name = is_setup_executable_name()
        && cli.dir.is_none()
        && cli.select_file.is_none()
        && !cli.open_recycle_bin
        && cli.open_tool.is_none()
        && cli.open_properties.is_none()
        && !cli.open_updater
        && cli.screenshot.is_none();

    if cli.run_setup || auto_setup_by_name {
        let icon = Arc::new(generate_app_icon());
        return velofm::ui::setup_wizard::run_setup_wizard(
            cli,
            velofm::ui::setup_wizard::WizardMode::Install,
            icon,
        );
    }

    if let Some(pid) = cli.wait_pid {
        velofm::platform::updater::wait_for_pid_exit(pid, 5000);
    }

    // Warm syntax highlighting assets on a background thread so startup stays instantaneous.
    velofm::tools::preview::warm_syntax_assets();

    let cfg = load_config();
    // Skip single-instance enforcement when `--screenshot` is passed so automated QA runs never block.
    let _single_instance_guard = if cfg.single_instance && cli.screenshot.is_none() {
        match velofm::platform::windows_api::try_acquire_single_instance_with_wait(
            cli.wait_pid.is_some(),
        ) {
            Some(guard) => Some(guard),
            None => return Ok(()),
        }
    } else {
        None
    };

    velofm::platform::updater::cleanup_post_update_artifacts();

    let icon = Arc::new(generate_app_icon());
    let (raw_w, raw_h) = if cfg.remember_window_size {
        (cfg.window_width, cfg.window_height)
    } else {
        (1360.0, 840.0)
    };
    let init_w = raw_w.clamp(920.0, 3840.0);
    let init_h = raw_h.clamp(600.0, 2160.0);

    let native_options = eframe::NativeOptions {
        persist_window: false,
        viewport: ViewportBuilder::default()
            .with_title("VeloFM")
            .with_app_id("velofm")
            .with_icon(icon)
            .with_inner_size([init_w, init_h])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "VeloFM",
        native_options,
        Box::new(move |cc| Ok(Box::new(VeloApp::new(cc, cli)))),
    )
}
