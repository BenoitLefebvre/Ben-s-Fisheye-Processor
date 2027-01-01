// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use fisheye_processor::app::{App, MIN_SIZE, TITLE};
use fisheye_processor::{preferences, updates};

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let options = eframe::NativeOptions {
        // The three lines about the title bar only matter on a Mac.
        viewport: egui::ViewportBuilder::default()
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_title(TITLE)
            .with_icon(icon)
            .with_app_id("fisheye-processor")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size(MIN_SIZE),
        ..Default::default()
    };
    // A photo can also be given on the command line.
    let photo = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            let mut app = App::new(&cc.egui_ctx)?;
            #[cfg(target_os = "macos")]
            {
                app.title_bar = fisheye_processor::title_bar::TitleBar::new(cc);
            }
            if let Some(folder) = preferences::folder() {
                app.remember_in(folder);
            }
            app.look_for_updates(updates::latest);
            if let Some(path) = photo {
                app.import(path);
            }
            Ok(Box::new(app))
        }),
    )
}
