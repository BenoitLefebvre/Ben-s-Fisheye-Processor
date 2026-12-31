// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
use fisheye_processor::app::{App, TITLE};
use fisheye_processor::render::Renderer;
use std::sync::Arc;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("the bundled icon is a valid PNG");
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(icon)
            .with_app_id("fisheye-processor")
            .with_inner_size([1200.0, 860.0])
            .with_min_inner_size([800.0, 650.0]),
        ..Default::default()
    };
    // Photos may be rendered with the window's device: allow the largest sizes.
    if let WgpuSetup::CreateNew(WgpuSetupCreateNew { device_descriptor, .. }) =
        &mut options.wgpu_options.wgpu_setup
    {
        let usual = device_descriptor.clone();
        *device_descriptor = Arc::new(move |adapter| eframe::wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..usual(adapter)
        });
    }
    // A photo can also be given on the command line.
    let photo = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            let window = cc.wgpu_render_state.as_ref().ok_or("The window has no graphics device")?;
            let renderer = Renderer::beside(&window.adapter, &window.device, &window.queue)?;
            let mut app = App::with_renderer(&cc.egui_ctx, renderer)?;
            if let Some(path) = photo {
                app.import(path);
            }
            Ok(Box::new(app))
        }),
    )
}
