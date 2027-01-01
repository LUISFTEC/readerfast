#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use readerfast::app::{ReaderApp, StartupAction};
use readerfast::integration::{
    capture_selected_text, try_forward_focus, try_forward_open_file, try_forward_read_text,
};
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

fn parse_startup_action() -> Option<StartupAction> {
    let standalone = std::env::var_os("READERFAST_STANDALONE").is_some();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if !standalone && try_forward_focus() {
            return None; // Enfocar instancia ya abierta sin duplicar
        }
        return Some(StartupAction::None);
    }

    match args[0].as_str() {
        "--read-selection" => {
            if let Some(text) = capture_selected_text(true) {
                if try_forward_read_text(&text, "Selección rápida") {
                    return None; // Ya enviado a la instancia abierta
                }
                return Some(StartupAction::ReadText {
                    text,
                    source: "Selección rápida".to_string(),
                });
            }
            Some(StartupAction::None)
        }
        "--read-clipboard" => {
            if let Some(text) = capture_selected_text(false) {
                if try_forward_read_text(&text, "Portapapeles") {
                    return None;
                }
                return Some(StartupAction::ReadText {
                    text,
                    source: "Portapapeles".to_string(),
                });
            }
            Some(StartupAction::None)
        }
        "--read-text" => {
            let text = args[1..].join(" ");
            if !text.trim().is_empty() {
                if try_forward_read_text(&text, "Texto externo") {
                    return None;
                }
                return Some(StartupAction::ReadText {
                    text,
                    source: "Texto externo".to_string(),
                });
            }
            Some(StartupAction::None)
        }
        other => {
            let path = PathBuf::from(other);
            let standalone = std::env::var_os("READERFAST_STANDALONE").is_some();
            if !standalone && path.is_file() && try_forward_open_file(&path) {
                return None; // Ya enviado a la instancia abierta
            }
            Some(StartupAction::OpenFile(path))
        }
    }
}

fn main() -> eframe::Result<()> {
    env_logger::init();

    let Some(startup) = parse_startup_action() else {
        return Ok(());
    };

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("ReaderFast")
        .with_inner_size([980.0, 700.0])
        .with_min_inner_size([620.0, 460.0])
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
        Box::new(move |_cc| Ok(Box::new(ReaderApp::new(startup)))),
    )
}
