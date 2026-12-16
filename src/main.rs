#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod aria2;
mod config;

use app::Aria2App;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .unwrap_or_default();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 680.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("Rust Aria2c Client")
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "Rust Aria2c Client",
        options,
        Box::new(|cc| Ok(Box::new(Aria2App::new(cc)))),
    )
}
