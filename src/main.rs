#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use egui::ViewportBuilder;
use velofm::app::VeloApp;
use velofm::model::{load_config, CliOptions};

fn main() -> eframe::Result<()> {
    let cli = CliOptions::parse_args();
    let cfg = load_config();

    let native_options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("VeloFM")
            .with_app_id("velofm")
            .with_inner_size([cfg.window_width, cfg.window_height])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "VeloFM",
        native_options,
        Box::new(move |cc| Ok(Box::new(VeloApp::new(cc, cli)))),
    )
}
