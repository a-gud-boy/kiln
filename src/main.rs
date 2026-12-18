mod app;
mod attachments;
mod backend;
mod client;
mod data;
mod gguf;
mod intro;
mod markdown;
mod theme;
mod types;
mod views;
mod widgets;

use app::KilnApp;
use eframe::egui;

fn load_app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/kiln-icon-256.png")).ok()
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("kiln")
        .with_title("Kiln — Local Model Studio")
        .with_inner_size([1380.0, 860.0])
        .with_min_inner_size([960.0, 620.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Kiln",
        options,
        Box::new(|cc| Ok(Box::new(KilnApp::new(cc)))),
    )
}
