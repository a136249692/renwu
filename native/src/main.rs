#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use glass_canvas_native::app::NativeApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("玻光画布 · 原生 Rust")
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([720.0, 540.0])
            .with_app_id("com.taskmanager.app"),
        ..Default::default()
    };
    eframe::run_native(
        "玻光画布",
        options,
        Box::new(|cc| Ok(Box::new(NativeApp::new(cc)))),
    )
}
