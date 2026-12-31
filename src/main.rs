// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use fisheye_processor::app::{App, TITLE};
use fisheye_processor::preferences;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(icon)
            .with_app_id("fisheye-processor")
            .with_inner_size([1200.0, 860.0])
            .with_min_inner_size([800.0, 650.0]),
        ..Default::default()
    };
    // A photo can also be given on the command line.
    let photo = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            let mut app = App::new(&cc.egui_ctx)?;
            if let Some(file) = preferences::file() {
                app.remember_in(file);
            }
            if let Some(path) = photo {
                app.import(path);
            }
            Ok(Box::new(app))
        }),
    )
}
