#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use readerfast::app::ReaderApp;
use std::path::PathBuf;

fn load_icon() -> Option<eframe::egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(eframe::egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    env_logger::init();

    let initial_file: Option<PathBuf> = std::env::args_os().nth(1).map(PathBuf::from);

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("ReaderFast — Lector de voz ultrarrápido")
        .with_inner_size([960.0, 690.0])
        .with_min_inner_size([640.0, 480.0])
        .with_drag_and_drop(true);

    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "ReaderFast",
        options,
        Box::new(move |_cc| Ok(Box::new(ReaderApp::new(initial_file)))),
    )
}
